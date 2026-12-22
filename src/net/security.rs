//! Oracle Net native encryption and data integrity ("Advanced Networking Option").
//!
//! Both ends exchange the algorithms they accept right after the ACCEPT packet, agree on a secret with
//! Diffie-Hellman, and from then on protect the payload of every DATA packet. Markers stay in clear.
use crate::error::{Error, Result};
use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
use des::{Des, TdesEde2, TdesEde3};
use md5::Md5;
use num_bigint::BigUint;
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha384, Sha512};

/// How strongly one side wants a protection, as in `SQLNET.ENCRYPTION_CLIENT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Level {
    /// Off unless the server asks for it.
    #[default]
    Accepted,
    /// Never.
    Rejected,
    /// On if the server allows it.
    Requested,
    /// On, or the connection fails.
    Required,
}

impl std::str::FromStr for Level {
    type Err = Error;
    fn from_str(s: &str) -> Result<Level> {
        Ok(match s.to_ascii_uppercase().as_str() {
            "ACCEPTED" => Level::Accepted,
            "REJECTED" => Level::Rejected,
            "REQUESTED" => Level::Requested,
            "REQUIRED" => Level::Required,
            _ => return Err(Error::Config(format!("unknown security level {s:?}"))),
        })
    }
}

macro_rules! algorithms {
    ($(#[$m:meta])* $name:ident { $($v:ident = $id:literal, $text:literal;)* }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($v = $id),* }
        impl $name {
            fn from_id(id: u8) -> Option<$name> {
                match id { $($id => Some($name::$v),)* _ => None }
            }
            /// Name used in sqlnet.ora.
            pub fn name(&self) -> &'static str {
                match self { $($name::$v => $text),* }
            }
        }
        impl std::str::FromStr for $name {
            type Err = Error;
            fn from_str(s: &str) -> Result<$name> {
                match s.to_ascii_uppercase().as_str() {
                    $($text => Ok($name::$v),)*
                    _ => Err(Error::Config(format!("unknown algorithm {s:?}"))),
                }
            }
        }
    };
}
algorithms! {
    /// Encryption algorithms with their wire identifiers.
    Encryption {
        Rc4_40 = 1, "RC4_40";
        Des56 = 2, "DES";
        Des40 = 3, "DES40";
        Rc4_256 = 6, "RC4_256";
        Rc4_56 = 8, "RC4_56";
        Rc4_128 = 10, "RC4_128";
        TripleDes112 = 11, "3DES112";
        TripleDes168 = 12, "3DES168";
        Aes128 = 15, "AES128";
        Aes192 = 16, "AES192";
        Aes256 = 17, "AES256";
    }
}
algorithms! {
    /// Checksum algorithms with their wire identifiers.
    Checksum {
        Md5 = 1, "MD5";
        Sha1 = 3, "SHA1";
        Sha512 = 4, "SHA512";
        Sha256 = 5, "SHA256";
        Sha384 = 6, "SHA384";
    }
}

/// Network protection wanted by the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Security {
    pub encryption: Level,
    /// In order of preference.
    pub encryption_types: Vec<Encryption>,
    pub checksum: Level,
    pub checksum_types: Vec<Checksum>,
}

impl Default for Security {
    /// Both services accepted, strong algorithms first.
    fn default() -> Security {
        use Encryption::*;
        Security {
            encryption: Level::Accepted,
            encryption_types: vec![Aes256, Aes192, Aes128, TripleDes168, TripleDes112, Rc4_256, Rc4_128, Rc4_56, Des56, Rc4_40, Des40],
            checksum: Level::Accepted,
            checksum_types: vec![Checksum::Sha256, Checksum::Sha384, Checksum::Sha512, Checksum::Sha1, Checksum::Md5],
        }
    }
}

impl Security {
    /// Insists on encryption and checksums.
    pub fn required() -> Security {
        Security { encryption: Level::Required, checksum: Level::Required, ..Default::default() }
    }
    /// No protection and no negotiation.
    pub fn off() -> Security {
        Security { encryption: Level::Rejected, checksum: Level::Rejected, ..Default::default() }
    }
    fn is_off(&self) -> bool {
        self.encryption == Level::Rejected && self.checksum == Level::Rejected
    }
    /// The byte announced twice in the CONNECT packet.
    pub(super) fn connect_flags(&self) -> u8 {
        if self.is_off() {
            4
        } else if [self.encryption, self.checksum].contains(&Level::Required) {
            0x11
        } else {
            1
        }
    }
    /// Error for a server that does not negotiate at all.
    pub(super) fn unavailable(&self) -> Result<()> {
        if [self.encryption, self.checksum].contains(&Level::Required) {
            return Err(net(12660, "encryption or checksumming is required but the server does not offer it"));
        }
        Ok(())
    }
}

fn net(code: u32, m: &str) -> Error {
    Error::Net { code, message: m.into() }
}

fn offer(level: Level, ids: Vec<u8>) -> Vec<u8> {
    match level {
        Level::Accepted => [vec![0], ids].concat(),
        Level::Rejected => vec![0],
        Level::Requested => [ids, vec![0]].concat(),
        Level::Required => ids,
    }
}

const MAGIC: u32 = 0xDEAD_BEEF;
/// Version 10.2.0.1.0, the last change of this layer.
const NA_VERSION: u32 = 0x0A20_0100;
const AUTHENTICATION: u16 = 1;
const ENCRYPTION: u16 = 2;
const INTEGRITY: u16 = 3;
const SUPERVISOR: u16 = 4;

mod field {
    pub const RAW: u16 = 1;
    pub const UB1: u16 = 2;
    pub const UB2: u16 = 3;
    #[cfg(test)]
    pub const UB4: u16 = 4;
    pub const VERSION: u16 = 5;
    pub const STATUS: u16 = 6;
}

struct Service {
    id: u16,
    error: u32,
    fields: Vec<(u16, Vec<u8>)>,
}

impl Service {
    fn new(id: u16, fields: Vec<(u16, Vec<u8>)>) -> Service {
        Service { id, error: 0, fields }
    }
    fn get(&self, i: usize, kind: u16) -> Result<&[u8]> {
        match self.fields.get(i) {
            Some((k, v)) if *k == kind => Ok(v),
            _ => Err(Error::proto(format!("security service {}: field {i} missing or of the wrong type", self.id))),
        }
    }
}

fn version() -> (u16, Vec<u8>) {
    (field::VERSION, NA_VERSION.to_be_bytes().to_vec())
}

fn encode(services: &[Service]) -> Vec<u8> {
    let mut b = Vec::new();
    for s in services {
        b.extend_from_slice(&s.id.to_be_bytes());
        b.extend_from_slice(&(s.fields.len() as u16).to_be_bytes());
        b.extend_from_slice(&s.error.to_be_bytes());
        for (kind, v) in &s.fields {
            b.extend_from_slice(&(v.len() as u16).to_be_bytes());
            b.extend_from_slice(&kind.to_be_bytes());
            b.extend_from_slice(v);
        }
    }
    let mut p = MAGIC.to_be_bytes().to_vec();
    p.extend_from_slice(&((b.len() + 13) as u16).to_be_bytes());
    p.extend_from_slice(&NA_VERSION.to_be_bytes());
    p.extend_from_slice(&(services.len() as u16).to_be_bytes());
    p.push(0);
    p.extend_from_slice(&b);
    p
}

struct Cursor<'a>(&'a [u8]);
impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.0.len() < n {
            return Err(Error::proto("truncated security negotiation"));
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn ub2(&mut self) -> Result<u16> {
        Ok(be(self.take(2)?) as u16)
    }
    fn ub4(&mut self) -> Result<u32> {
        Ok(be(self.take(4)?))
    }
}
fn be(b: &[u8]) -> u32 {
    b.iter().fold(0, |a, &x| a << 8 | x as u32)
}

/// Total message length once the first six bytes are known.
pub(super) fn message_len(b: &[u8]) -> Option<usize> {
    b.get(4..6).map(|l| be(l) as usize)
}

fn decode(b: &[u8]) -> Result<Vec<Service>> {
    let mut c = Cursor(b);
    if c.ub4()? != MAGIC {
        return Err(Error::proto("security negotiation expected"));
    }
    c.ub2()?;
    c.ub4()?;
    let n = c.ub2()?;
    c.take(1)?;
    let mut v = Vec::new();
    for _ in 0..n {
        let (id, count, error) = (c.ub2()?, c.ub2()?, c.ub4()?);
        let mut fields = Vec::new();
        for _ in 0..count {
            let (len, kind) = (c.ub2()?, c.ub2()?);
            fields.push((kind, c.take(len as usize)?.to_vec()));
        }
        v.push(Service { id, error, fields });
    }
    Ok(v)
}

/// First message of the client.
pub(super) fn hello(s: &Security) -> Result<Vec<u8>> {
    let mut list = Vec::new();
    list.extend_from_slice(&MAGIC.to_be_bytes());
    list.extend_from_slice(&3u16.to_be_bytes());
    list.extend_from_slice(&4u32.to_be_bytes());
    for id in [SUPERVISOR, AUTHENTICATION, ENCRYPTION, INTEGRITY] {
        list.extend_from_slice(&id.to_be_bytes());
    }
    Ok(encode(&[
        Service::new(SUPERVISOR, vec![version(), (field::RAW, crate::auth::random(8)?), (field::RAW, list)]),
        // No external authentication service offered.
        Service::new(AUTHENTICATION, vec![version(), (field::UB2, vec![0xE0, 0xE1]), (field::STATUS, vec![0xFC, 0xFF])]),
        Service::new(ENCRYPTION, vec![version(), (field::RAW, offer(s.encryption, s.encryption_types.iter().map(|t| *t as u8).collect()))]),
        Service::new(INTEGRITY, vec![version(), (field::RAW, offer(s.checksum, s.checksum_types.iter().map(|t| *t as u8).collect()))]),
    ]))
}

/// Result of the negotiation: a second message for the server, if any, and the protection.
pub(super) type Outcome = (Option<Vec<u8>>, Option<Protection>);

/// Evaluates the server's answer.
pub(super) fn answer(s: &Security, reply: &[u8]) -> Result<Outcome> {
    let services = decode(reply)?;
    if let Some(e) = services.iter().find(|s| s.error != 0) {
        let what = match e.error {
            12650 => "client and server have no common encryption or checksum algorithm",
            12645 => "a parameter is missing in the server's sqlnet.ora; 9i needs SQLNET.CRYPTO_SEED for encryption and checksums",
            _ => "security negotiation failed",
        };
        return Err(net(e.error, what));
    }
    let find = |id: u16| services.iter().find(|s| s.id == id).ok_or_else(|| Error::proto(format!("the server did not answer for security service {id}")));
    let bad = || net(12650, "the server chose an algorithm that was not offered");
    let id = find(ENCRYPTION)?.get(1, field::UB1)?[0];
    let encryption = if id == 0 { None } else { Some(Encryption::from_id(id).filter(|a| s.encryption != Level::Rejected && s.encryption_types.contains(a)).ok_or_else(bad)?) };
    let integrity = find(INTEGRITY)?;
    let id = integrity.get(1, field::UB1)?[0];
    let checksum = if id == 0 { None } else { Some(Checksum::from_id(id).filter(|a| s.checksum != Level::Rejected && s.checksum_types.contains(a)).ok_or_else(bad)?) };
    if encryption.is_none() && s.encryption == Level::Required || checksum.is_none() && s.checksum == Level::Required {
        return Err(net(12660, "the server refused the required encryption or checksumming"));
    }
    if integrity.fields.len() < 8 {
        if encryption.is_some() || checksum.is_some() {
            return Err(Error::proto("security negotiation without key exchange"));
        }
        return Ok((None, None));
    }
    let bits = be(integrity.get(2, field::UB2)?) as usize;
    let size = (be(integrity.get(3, field::UB2)?) as usize).div_ceil(8);
    let (base, modulus) = (integrity.get(4, field::RAW)?, integrity.get(5, field::RAW)?);
    let (theirs, iv) = (integrity.get(6, field::RAW)?, integrity.get(7, field::RAW)?);
    if bits == 0 || size < 8 || modulus.len() != size || theirs.len() != size {
        return Err(Error::proto("bad key exchange parameters"));
    }
    let mut x = crate::auth::random(bits.div_ceil(8))?;
    x[0] &= 0xFF >> (x.len() * 8 - bits);
    let (public, secret) = key_exchange(base, modulus, theirs, &x)?;
    let message = encode(&[Service::new(INTEGRITY, vec![(field::RAW, public)])]);
    let p = Protection::new(encryption, checksum, &secret, iv, false)?;
    Ok((Some(message), (encryption.is_some() || checksum.is_some()).then_some(p)))
}

/// Diffie-Hellman: our public value and the shared secret, both as long as the modulus.
fn key_exchange(base: &[u8], modulus: &[u8], theirs: &[u8], private: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let n = |b: &[u8]| BigUint::from_bytes_be(b);
    let (m, x) = (n(modulus), n(private));
    if m.bits() < 2 || n(theirs) >= m || n(theirs).bits() < 2 {
        return Err(Error::proto("bad key exchange parameters"));
    }
    let pad = |v: BigUint| {
        let b = v.to_bytes_be();
        [vec![0; modulus.len() - b.len()], b].concat()
    };
    Ok((pad(n(base).modpow(&x, &m)), pad(n(theirs).modpow(&x, &m))))
}

#[derive(Clone)]
struct Rc4 {
    s: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4 {
    fn new(key: &[u8]) -> Rc4 {
        let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
            s.swap(i, j as usize);
        }
        Rc4 { s, i: 0, j: 0 }
    }
    fn apply(&mut self, data: &mut [u8]) {
        for b in data {
            self.i = self.i.wrapping_add(1);
            self.j = self.j.wrapping_add(self.s[self.i as usize]);
            self.s.swap(self.i as usize, self.j as usize);
            *b ^= self.s[self.s[self.i as usize].wrapping_add(self.s[self.j as usize]) as usize];
        }
    }
    fn stream(&mut self, n: usize) -> Vec<u8> {
        let mut v = vec![0; n];
        self.apply(&mut v);
        v
    }
}

/// The pair of RC4 streams used for the two directions, and the generator they are re-keyed from.
struct Streams {
    master: Rc4,
    len: usize,
    checksum: bool,
    server: bool,
    send: Rc4,
    receive: Rc4,
}

impl Streams {
    fn new(key: &[u8], len: usize, iv: &[u8], checksum: bool, server: bool) -> Streams {
        let master = Rc4::new(&[&key[key.len() - len..], &[if checksum { 0xFF } else { 0x7B }], iv].concat());
        let mut s = Streams { send: master.clone(), receive: master.clone(), master, len, checksum, server };
        s.renew();
        s
    }
    fn renew(&mut self) {
        // The generator encrypts a constant block: 15 zeros, then blanks.
        let mut k: Vec<u8> = (0..self.len).map(|i| if i < 15 { 0 } else { b' ' }).collect();
        self.master.apply(&mut k);
        let (to_server, to_client) = if self.checksum {
            (Rc4::new(&[&k[..], &[0x5A]].concat()), Rc4::new(&[&k[..], &[0xB4]].concat()))
        } else {
            let mut other = k.clone();
            other[self.len - 1] ^= 0xAA;
            (Rc4::new(&k), Rc4::new(&other))
        };
        (self.send, self.receive) = if self.server { (to_client, to_server) } else { (to_server, to_client) };
    }
}

/// AES-128 in CBC mode without padding, continuing from one buffer to the next.
struct Chain {
    aes: aes::Aes128,
    last: [u8; 16],
}

impl Chain {
    fn new(key: &[u8], iv: &[u8]) -> Chain {
        Chain { aes: aes::Aes128::new(GenericArray::from_slice(key)), last: iv.try_into().expect("16 bytes") }
    }
    fn encrypt(&mut self, data: &mut [u8]) {
        for b in data.chunks_exact_mut(16) {
            b.iter_mut().zip(self.last).for_each(|(b, l)| *b ^= l);
            self.aes.encrypt_block(GenericArray::from_mut_slice(b));
            self.last.copy_from_slice(b);
        }
    }
}

/// Salts of SHA-2 checksums: each is the encryption of the one before.
struct AesSalts {
    master: Chain,
    block: [u8; 32],
    server: bool,
    send: (Chain, Vec<u8>),
    receive: (Chain, Vec<u8>),
}

impl AesSalts {
    fn new(secret: &[u8], iv: &[u8], size: usize, server: bool) -> AesSalts {
        // As with RC4, only 40 bits of the secret are used.
        let mut key = [0; 16];
        key[..5].copy_from_slice(&secret[..5]);
        key[5] = 0xFF;
        let iv = &iv[..16];
        let mut s = AesSalts { master: Chain::new(&key, iv), block: [0; 32], server, send: (Chain::new(&key, iv), vec![0; size]), receive: (Chain::new(&key, iv), vec![0; size]) };
        s.renew();
        s
    }
    fn renew(&mut self) {
        self.master.encrypt(&mut self.block);
        let (key, iv) = self.block.split_at(16);
        self.master = Chain::new(key, iv);
        let chain = |mark| {
            let mut k = key.to_vec();
            k[5] = mark;
            Chain::new(&k, iv)
        };
        let (to_server, to_client) = (chain(0x5A), chain(0xB4));
        (self.send.0, self.receive.0) = if self.server { (to_client, to_server) } else { (to_server, to_client) };
    }
}

enum Salts {
    Rc4(Box<Streams>),
    Aes(Box<AesSalts>),
}

impl Salts {
    fn next(&mut self, size: usize, send: bool) -> Vec<u8> {
        match self {
            Salts::Rc4(s) => if send { &mut s.send } else { &mut s.receive }.stream(size),
            Salts::Aes(s) => {
                let (chain, salt) = if send { &mut s.send } else { &mut s.receive };
                chain.encrypt(salt);
                salt.clone()
            }
        }
    }
    fn renew(&mut self) {
        match self {
            Salts::Rc4(s) => s.renew(),
            Salts::Aes(s) => s.renew(),
        }
    }
}

/// Raw block encryption or decryption of one block in place.
trait Block: Send {
    fn size(&self) -> usize;
    fn encrypt(&self, b: &mut [u8]);
    fn decrypt(&self, b: &mut [u8]);
}
macro_rules! block {
    ($($t:ty, $n:literal;)*) => {$(
        impl Block for $t {
            fn size(&self) -> usize { $n }
            fn encrypt(&self, b: &mut [u8]) { self.encrypt_block(GenericArray::from_mut_slice(b)) }
            fn decrypt(&self, b: &mut [u8]) { self.decrypt_block(GenericArray::from_mut_slice(b)) }
        }
    )*};
}
block! { Des, 8; TdesEde2, 8; TdesEde3, 8; aes::Aes128, 16; aes::Aes192, 16; aes::Aes256, 16; }

const DES_IV: [u8; 8] = [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF];

/// Reduces a DES key to 40 effective bits.
fn weaken(key: &[u8]) -> Vec<u8> {
    let k: Vec<u8> = key[..8].iter().map(|b| b & 0xFE).collect();
    let des = |by: [u8; 8]| {
        let mut b = k.clone();
        Block::encrypt(&Des::new(&by.into()), &mut b);
        b
    };
    let (a, b) = (des([0x67, 0x62, 0xAE, 0xDA, 0x74, 0xEB, 0xA4, 0xA9]), des([0x58, 0xD2, 0x1A, 0x89, 0x07, 0x00, 0xC5, 0xBC]));
    (0..8).map(|i| (a[i] ^ b[i]) & [0x0E, 0xFE][i % 2]).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Latch {
    Open,
    Encrypt,
    Decrypt,
}

/// Whether to use block encryption for an operation that would normally use `natural`.
fn latch(des: &mut Option<Latch>, natural: Latch) -> bool {
    let l = match des {
        None => natural,
        Some(l) => {
            if *l == Latch::Open {
                *l = natural;
            }
            *l
        }
    };
    l == Latch::Encrypt
}

// One per session; the size does not matter.
#[allow(clippy::large_enum_variant)]
enum Cipher {
    Stream(Streams),
    Chain {
        block: Box<dyn Block>,
        /// Chaining value. AES starts every message with zeros. DES carries it over from message to
        /// message, whichever way they travel.
        iv: Vec<u8>,
        /// `None` for AES. With DES the first operation after (re)keying decides whether the block
        /// encryption or the block decryption is used, for both directions from then on.
        des: Option<Latch>,
        /// DES40 only: the reduced key, which is reduced once more by every re-keying.
        weak: Option<Vec<u8>>,
    },
}

impl Cipher {
    fn new(a: Encryption, key: &[u8], iv: &[u8], server: bool) -> Result<Cipher> {
        use Encryption::*;
        let need = match a {
            Rc4_40 => 5,
            Rc4_56 => 7,
            Des40 | Des56 => 8,
            Rc4_128 | TripleDes112 | Aes128 => 16,
            TripleDes168 | Aes192 => 24,
            Rc4_256 | Aes256 => 32,
        };
        let k = key.get(..need).ok_or_else(|| Error::proto("the negotiated key is too short"))?;
        let mut weak = None;
        let block: Box<dyn Block> = match a {
            Rc4_40 | Rc4_56 | Rc4_128 | Rc4_256 => return Ok(Cipher::Stream(Streams::new(key, need, iv, false, server))),
            Des40 => {
                weak = Some(weaken(k));
                Box::new(Des::new(GenericArray::from_slice(&weaken(k))))
            }
            Des56 => Box::new(Des::new(GenericArray::from_slice(k))),
            TripleDes112 => Box::new(TdesEde2::new(GenericArray::from_slice(k))),
            TripleDes168 => Box::new(TdesEde3::new(GenericArray::from_slice(k))),
            Aes128 => Box::new(aes::Aes128::new(GenericArray::from_slice(k))),
            Aes192 => Box::new(aes::Aes192::new(GenericArray::from_slice(k))),
            Aes256 => Box::new(aes::Aes256::new(GenericArray::from_slice(k))),
        };
        if block.size() == 8 {
            return Ok(Cipher::Chain { block, iv: DES_IV.to_vec(), des: Some(Latch::Open), weak });
        }
        Ok(Cipher::Chain { block, iv: vec![0; 16], des: None, weak })
    }
    fn renew(&mut self) {
        match self {
            Cipher::Stream(s) => s.renew(),
            Cipher::Chain { block, iv, des, weak } => {
                if let Some(k) = weak {
                    *k = weaken(k);
                    *block = Box::new(Des::new(GenericArray::from_slice(k)));
                }
                if let Some(l) = des {
                    *l = Latch::Open;
                    iv.copy_from_slice(&DES_IV);
                }
            }
        }
    }
    fn overhead(&self) -> usize {
        match self {
            Cipher::Stream(_) => 1,
            Cipher::Chain { block, .. } => block.size() + 1,
        }
    }
    fn encrypt(&mut self, data: &mut Vec<u8>) {
        match self {
            Cipher::Stream(s) => {
                s.send.apply(data);
                data.push(0);
            }
            Cipher::Chain { block, iv, des, .. } => {
                let n = block.size();
                let pad = n - data.len() % n;
                data.resize(data.len() + pad % n, 0);
                let enc = latch(des, Latch::Encrypt);
                let mut last = iv.clone();
                for b in data.chunks_mut(n) {
                    b.iter_mut().zip(&last).for_each(|(b, l)| *b ^= l);
                    if enc { block.encrypt(b) } else { block.decrypt(b) }
                    last.copy_from_slice(b);
                }
                if des.is_some() {
                    *iv = last;
                }
                data.push((pad % n) as u8 + 1);
            }
        }
    }
    fn decrypt(&mut self, data: &mut Vec<u8>) -> Result<()> {
        let bad = || Error::proto("malformed encrypted packet");
        let pad = data.pop().ok_or_else(bad)? as usize;
        match self {
            Cipher::Stream(s) => s.receive.apply(data),
            Cipher::Chain { block, iv, des, .. } => {
                let n = block.size();
                if data.len() % n != 0 || pad == 0 || pad > n || pad > data.len() + 1 {
                    return Err(bad());
                }
                let enc = latch(des, Latch::Decrypt);
                let mut last = iv.clone();
                for b in data.chunks_mut(n) {
                    let this = b.to_vec();
                    if enc { block.encrypt(b) } else { block.decrypt(b) }
                    b.iter_mut().zip(&last).for_each(|(b, l)| *b ^= l);
                    last = this;
                }
                if des.is_some() {
                    *iv = last;
                }
                data.truncate(data.len() - (pad - 1));
            }
        }
        Ok(())
    }
}

fn digest(kind: Checksum, data: &[u8], salt: &[u8]) -> Vec<u8> {
    match kind {
        Checksum::Md5 => Md5::new().chain_update(data).chain_update(salt).finalize().to_vec(),
        Checksum::Sha1 => Sha1::new().chain_update(data).chain_update(salt).finalize().to_vec(),
        Checksum::Sha256 => Sha256::new().chain_update(data).chain_update(salt).finalize().to_vec(),
        Checksum::Sha384 => Sha384::new().chain_update(data).chain_update(salt).finalize().to_vec(),
        Checksum::Sha512 => Sha512::new().chain_update(data).chain_update(salt).finalize().to_vec(),
    }
}

/// Active protection of a session.
pub struct Protection {
    cipher: Option<(Encryption, Cipher)>,
    checksum: Option<(Checksum, Salts)>,
}

impl std::fmt::Debug for Protection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Protection({:?}, {:?})", self.encryption(), self.checksum())
    }
}

impl Protection {
    fn new(encryption: Option<Encryption>, checksum: Option<Checksum>, secret: &[u8], iv: &[u8], server: bool) -> Result<Protection> {
        Ok(Protection {
            cipher: encryption.map(|e| Cipher::new(e, secret, iv, server).map(|c| (e, c))).transpose()?,
            checksum: match checksum {
                Some(c @ (Checksum::Md5 | Checksum::Sha1)) => Some((c, Salts::Rc4(Box::new(Streams::new(secret, 5, iv, true, server))))),
                Some(_) if secret.len() < 5 || iv.len() < 16 => return Err(net(12650, "the key exchange is too short for SHA-2 checksums")),
                Some(c) => Some((c, Salts::Aes(Box::new(AesSalts::new(secret, iv, digest(c, &[], &[]).len(), server))))),
                None => None,
            },
        })
    }
    pub fn encryption(&self) -> Option<Encryption> {
        self.cipher.as_ref().map(|c| c.0)
    }
    pub fn checksum(&self) -> Option<Checksum> {
        self.checksum.as_ref().map(|c| c.0)
    }
    /// Most bytes that [`Protection::seal`] adds.
    pub(super) fn overhead(&self) -> usize {
        self.cipher.as_ref().map_or(0, |c| c.1.overhead()) + self.checksum.as_ref().map_or(0, |c| digest(c.0, &[], &[]).len()) + 1
    }
    /// Protects the payload of one DATA packet.
    pub(super) fn seal(&mut self, data: &[u8]) -> Vec<u8> {
        let mut v = data.to_vec();
        if let Some((kind, s)) = &mut self.checksum {
            let salt = s.next(digest(*kind, &[], &[]).len(), true);
            v.extend(digest(*kind, data, &salt));
        }
        if let Some((_, c)) = &mut self.cipher {
            c.encrypt(&mut v);
        }
        v.push(0); // keys not mixed with the password
        v
    }
    pub(super) fn open(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        let mut v = data.to_vec();
        v.pop().ok_or_else(|| Error::proto("empty protected packet"))?;
        if let Some((_, c)) = &mut self.cipher {
            c.decrypt(&mut v)?;
        }
        if let Some((kind, s)) = &mut self.checksum {
            let n = digest(*kind, &[], &[]).len();
            let at = v.len().checked_sub(n).ok_or_else(|| Error::proto("protected packet without checksum"))?;
            let sum = v.split_off(at);
            if sum != digest(*kind, &v, &s.next(n, false)) {
                return Err(net(12656, "cryptographic checksum mismatch"));
            }
        }
        Ok(v)
    }
    /// Restarts the key streams, as both ends do after a break.
    pub(super) fn renew(&mut self) {
        if let Some((_, c)) = &mut self.cipher {
            c.renew();
        }
        if let Some((_, s)) = &mut self.checksum {
            s.renew();
        }
    }
}

#[cfg(test)]
pub(super) mod server {
    //! The other side of the negotiation, for tests.
    use super::*;
    const P: [u8; 32] = [
        0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        0x43,
    ];
    /// Answers a client's hello with the given choices.
    pub fn reply(hello: &[u8], e: u8, c: u8) -> Vec<u8> {
        assert_eq!(decode(hello).unwrap().len(), 4);
        let g = [vec![0; 31], vec![2]].concat();
        let public = key_exchange(&g, &P, &g, &[7; 16]).unwrap().0;
        encode(&[
            Service::new(SUPERVISOR, vec![version(), (field::STATUS, vec![0, 31]), (field::UB4, vec![0; 4])]),
            Service::new(AUTHENTICATION, vec![version(), (field::STATUS, vec![0xFB, 0xFF])]),
            Service::new(ENCRYPTION, vec![version(), (field::UB1, vec![e])]),
            Service::new(
                INTEGRITY,
                vec![version(), (field::UB1, vec![c]), (field::UB2, vec![0, 128]), (field::UB2, vec![1, 0]), (field::RAW, g), (field::RAW, P.to_vec()), (field::RAW, public), (field::RAW, vec![5; 16])],
            ),
        ])
    }
    pub fn finish(second: &[u8], e: u8, c: u8) -> Protection {
        let s = decode(second).unwrap();
        let secret = key_exchange(&[2], &P, s[0].get(0, field::RAW).unwrap(), &[7; 16]).unwrap().1;
        Protection::new(Encryption::from_id(e), Checksum::from_id(c), &secret, &[5; 16], true).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{hex, unhex};

    fn seq(n: usize, start: u8) -> Vec<u8> {
        (0..n).map(|i| start.wrapping_add((i * 7) as u8)).collect()
    }

    /// Three consecutive messages per algorithm; expected values recorded from an existing implementation.
    #[test]
    fn ciphers_match_recorded_vectors() {
        let vectors = "\
RC4_40 b24aa9181900 a4f9aba1b8ae0d64d4646422b4b5736e00 2116d889a16aa2bb14ee5b52cd19856f3e1b97f85500
RC4_56 7b67b1be8e00 afeccc7bd77d8783651138bb73ac80b000 1a96cd13359b5ea2a45a5c063f391b8eba07c2cbf600
RC4_128 6f090db40800 705f6b548d61ea45ef5764fe214403fa00 2f1316a565586669b205f3b65cc5464b9e5149cfad00
RC4_256 62c89e954200 42da7da45236f40c4ed9dfc65a1332f400 4175f7116e1d429fa7c382a57aa382a4001ea79ba300
DES40 0dc29346dd72a67f04 b050d36044a105cd5be31227d53c61fd01 324403e348ac50f64bdacef9b497d6774793285cd1eeb8a704
DES 18a57f36665248eb04 8f71b4889873868c1c7c4e85f304c23f01 269628fc5f246894065584ad74818d4db1896b98130bc0f204
3DES112 280f73931d3cef9b04 8ebb61a4544b9e76ce8c831271f0804e01 29abaa4ca5f9a9e7a57e64d2e599cab17416e31b7f05647c04
3DES168 b84c6005eabae71104 95961366bfa88d2ce4beb3d4e7b156e501 ecc38cebfb06d9c387d029049478a17e37e21f72d0a18bb804
AES128 4ed7bf7355116e3e9512e1fa52fa7d3a0c 874db6ceb5257eaa874641e0871c8fe801 774ce6fc90dd20cb38c05df9a380056581d860e7accf3453ad3802fa9d7bb27e0c
AES192 b23cfa1dc2aadf7a3cccf42727fa49aa0c 83b5f4d06d7015f92abf9e62e380d48601 9e3bad22884fd8aff7b9b2cf051f189f8fca9f3340afd2026e2ffbeb7eb384d50c
AES256 fd1317ed0a9a23a46551e0ea67a904240c b48baaa7533e4c4d26f2f52d147c45fa01 c17fd6ba385bb4d9c1580f08febc5cffde369e7effb9821df3b6203f5a6bba2c0c";
        let (key, iv) = (seq(64, 17), seq(32, 90));
        let mut seen = 0;
        for line in vectors.lines() {
            let w: Vec<&str> = line.split(' ').collect();
            let a: Encryption = w[0].parse().unwrap();
            let (mut c, mut s) = (Cipher::new(a, &key, &iv, false).unwrap(), Cipher::new(a, &key, &iv, true).unwrap());
            for (i, (n, start)) in [(5, 1), (16, 2), (21, 3)].into_iter().enumerate() {
                let mut m = seq(n, start);
                c.encrypt(&mut m);
                assert_eq!(hex(&m).to_lowercase(), w[i + 1], "{a:?} message {i}");
                s.decrypt(&mut m).unwrap();
                assert_eq!(m, seq(n, start), "{a:?}");
            }
            seen += 1;
        }
        assert_eq!(seen, 11);
        for (kind, want) in [
            (Checksum::Md5, ["527db01d2af04e425e864b35afc9191d", "6b7ff0c52c7db25ddb13ec7646c17470"]),
            (Checksum::Sha1, ["5f2f06f8afa7010884cc2e4be966546d7053fafe", "bc9d025307d2de8bcfc12e247f6b45103700c313"]),
        ] {
            let mut s = Streams::new(&key, 5, &iv, true, false);
            for (i, w) in want.iter().enumerate() {
                let w = unhex(w.as_bytes()).unwrap();
                assert_eq!(digest(kind, &seq(20, 4 + i as u8), &s.send.stream(w.len())), w);
            }
        }
        for (kind, want) in [
            (
                Checksum::Sha256,
                [
                    "5a473220aaf9268606939ff776a66f82cbf5685bab7f597a39784e070f16e316",
                    "d7125e407ddef4f336e680d59ba4e63de289e297875938ebf886d2fc6b512a76",
                ],
            ),
            (
                Checksum::Sha384,
                [
                    "217014f753fd36f813ab9d9db3e3c190bedd6d9916bbc3beb053c83bd611fef1bc33ea6a96b92218d36ebe92013ced23",
                    "20894c8bd8e211034e8a1bc44d0e2109fe34af12fc129a2b2eb97f8dc810f917161ab41359aae982b8e7cb939037e2ff",
                ],
            ),
            (
                Checksum::Sha512,
                [
                    "16f0d9be9ba046ff011010dd06eae7c941c71cdc84b7f2637f6f06a80450d1537aaeaf54b293350a4ae7956bf4ffc79ebe7a50e5cdc6fd86c3f480447e474300",
                    "c42d8c0fbe7ef2b224e05fbf95ffa73d092d9954aebeda6a34aca4f8ad92e87be714e038cc93578ad267f4a7c07ffba5391a1977a4e302d06aac602dcc5a9ae2",
                ],
            ),
        ] {
            let size = want[0].len() / 2;
            let mut s = AesSalts::new(&key, &iv, size, false);
            for (i, w) in want.iter().enumerate() {
                let (chain, salt) = &mut s.send;
                chain.encrypt(salt);
                assert_eq!(hex(&digest(kind, &seq(20, 4 + i as u8), salt)).to_lowercase(), *w);
            }
        }
    }

    #[test]
    fn negotiation_and_traffic_both_ways() {
        let s = Security::default();
        for e in [0, 1, 2, 3, 6, 8, 10, 11, 12, 15, 16, 17] {
            for c in [0, 1, 3, 4, 5, 6] {
                let (second, p) = answer(&s, &server::reply(&hello(&s).unwrap(), e, c)).unwrap();
                let Some(mut p) = p else {
                    assert_eq!((e, c), (0, 0));
                    continue;
                };
                let mut srv = server::finish(&second.unwrap(), e, c);
                for round in 0..4 {
                    if round == 2 {
                        // As after an error: the server speaks first on the new keys.
                        p.renew();
                        srv.renew();
                        assert_eq!(p.open(&srv.seal(b"ORA-")).unwrap(), b"ORA-");
                    }
                    let m = seq(37 + round, 1);
                    let sealed = p.seal(&m);
                    assert!(sealed.len() <= m.len() + p.overhead());
                    assert_eq!(srv.open(&sealed).unwrap(), m);
                    assert_eq!(p.open(&srv.seal(&m)).unwrap(), m);
                }
                if c != 0 {
                    let mut m = srv.seal(b"abcdefgh");
                    m[0] ^= 1;
                    assert_eq!(p.open(&m).unwrap_err().code(), Some(12656));
                }
            }
        }
    }

    #[test]
    fn levels_are_enforced() {
        let h = hello(&Security::required()).unwrap();
        assert_eq!(answer(&Security::required(), &server::reply(&h, 17, 0)).unwrap_err().code(), Some(12660));
        let weak = Security { encryption_types: vec![Encryption::Aes256], ..Default::default() };
        assert_eq!(answer(&weak, &server::reply(&h, 1, 0)).unwrap_err().code(), Some(12650));
        assert_eq!(answer(&Security::off(), &server::reply(&h, 17, 0)).unwrap_err().code(), Some(12650));
        assert_eq!((Security::off().connect_flags(), Security::default().connect_flags(), Security::required().connect_flags()), (4, 1, 0x11));
        for i in 0..40 {
            assert!(decode(&h[..i]).is_err());
        }
    }
}
