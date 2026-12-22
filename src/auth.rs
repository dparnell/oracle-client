//! Logon cryptography: O5LOGON with 10g, 11g and 12c password verifiers.
use crate::error::{Error, Result};
use aes::cipher::{block_padding::{NoPadding, Pkcs7}, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use hmac::{Hmac, Mac};
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha512};

/// Verifier types announced in the flags of `AUTH_VFR_DATA`.
const VERIFIER_10G: u32 = 2361;
const VERIFIER_11G_1: u32 = 0xb152;
const VERIFIER_11G_2: u32 = 0x1b25;
const VERIFIER_12C: u32 = 0x4815;

pub fn random(n: usize) -> Result<Vec<u8>> {
    let mut v = vec![0; n];
    getrandom::getrandom(&mut v).map_err(|e| Error::Config(format!("no system randomness: {e}")))?;
    Ok(v)
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}
pub fn unhex(s: &[u8]) -> Result<Vec<u8>> {
    let d = |c: u8| (c as char).to_digit(16).ok_or_else(|| Error::proto("invalid hex data in logon reply"));
    s.chunks(2).map(|c| Ok((d(c[0])? * 16 + d(*c.get(1).unwrap_or(&b'x'))?) as u8)).collect()
}

macro_rules! by_key {
    ($key:expr, $mode:ident, $e:expr) => {
        match $key.len() {
            16 => $e(cbc::$mode::<aes::Aes128>::new_from_slices($key, &[0; 16]).unwrap()),
            24 => $e(cbc::$mode::<aes::Aes192>::new_from_slices($key, &[0; 16]).unwrap()),
            _ => $e(cbc::$mode::<aes::Aes256>::new_from_slices($key, &[0; 16]).unwrap()),
        }
    };
}
trait Enc {
    fn run(self, d: &[u8], pad: bool) -> Vec<u8>;
}
impl<C: BlockEncryptMut> Enc for C {
    fn run(self, d: &[u8], pad: bool) -> Vec<u8> {
        if pad { self.encrypt_padded_vec_mut::<Pkcs7>(d) } else { self.encrypt_padded_vec_mut::<NoPadding>(d) }
    }
}
trait Dec {
    fn run(self, d: &[u8]) -> Option<Vec<u8>>;
}
impl<C: BlockDecryptMut> Dec for C {
    fn run(self, d: &[u8]) -> Option<Vec<u8>> {
        self.decrypt_padded_vec_mut::<NoPadding>(d).ok()
    }
}
fn encrypt(key: &[u8], d: &[u8], pad: bool) -> Vec<u8> {
    by_key!(key, Encryptor, |c| Enc::run(c, d, pad))
}
fn decrypt(key: &[u8], d: &[u8]) -> Result<Vec<u8>> {
    by_key!(key, Decryptor, |c| Dec::run(c, d)).ok_or_else(|| Error::proto("bad ciphertext length in logon reply"))
}

fn pbkdf2(password: &[u8], salt: &[u8], iterations: u32, len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let base = Hmac::<Sha512>::new_from_slice(password).expect("any key length");
    for block in 1u32.. {
        if out.len() >= len {
            break;
        }
        let mut m = base.clone();
        m.update(salt);
        m.update(&block.to_be_bytes());
        let mut u = m.finalize().into_bytes();
        let mut t = u;
        for _ in 1..iterations {
            let mut m = base.clone();
            m.update(&u);
            u = m.finalize().into_bytes();
            t.iter_mut().zip(&u).for_each(|(a, b)| *a ^= b);
        }
        out.extend_from_slice(&t);
    }
    out.truncate(len);
    out
}

/// The 10g password hash: two DES-CBC passes over upper-cased UTF-16BE `user || password`.
pub fn hash_10g(user: &str, password: &str) -> [u8; 8] {
    let mut d: Vec<u8> = user.chars().chain(password.chars()).flat_map(char::to_uppercase).collect::<String>().encode_utf16().flat_map(u16::to_be_bytes).collect();
    d.resize(d.len().div_ceil(8) * 8, 0);
    let last = |k: &[u8]| -> [u8; 8] {
        let v = cbc::Encryptor::<des::Des>::new_from_slices(k, &[0; 8]).unwrap().encrypt_padded_vec_mut::<NoPadding>(&d);
        v[v.len() - 8..].try_into().unwrap()
    };
    last(&last(&[0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]))
}

/// What the server returned to the session key request.
#[derive(Debug, Default, Clone)]
pub struct Challenge {
    pub session_key: Vec<u8>,
    pub verifier_data: Vec<u8>,
    pub verifier_type: u32,
    pub csk_salt: Vec<u8>,
    pub vgen_count: u32,
    pub sder_count: u32,
}

/// The client half of the key exchange.
#[derive(Debug, Clone)]
pub struct Response {
    /// Value for `AUTH_SESSKEY`.
    pub session_key: String,
    /// Value for `AUTH_PASSWORD`.
    pub password: String,
    /// Value for `AUTH_PBKDF2_SPEEDY_KEY` (12c verifiers).
    pub speedy_key: Option<String>,
    /// Key that protects this and later password exchanges.
    pub key: Vec<u8>,
}

struct Secrets {
    hash: Vec<u8>,
    pbkdf2_key: Option<Vec<u8>>,
    combo_len: usize,
}

fn secrets(c: &Challenge, user: &str, password: &str) -> Result<Secrets> {
    let salt = unhex(&c.verifier_data)?;
    Ok(match c.verifier_type {
        VERIFIER_12C => {
            if c.vgen_count == 0 || c.vgen_count > 10_000_000 {
                return Err(Error::proto("implausible PBKDF2 iteration count"));
            }
            let k = pbkdf2(password.as_bytes(), &[&salt[..], b"AUTH_PBKDF2_SPEEDY_KEY"].concat(), c.vgen_count, 64);
            let h = Sha512::new().chain_update(&k).chain_update(&salt).finalize()[..32].to_vec();
            Secrets { hash: h, pbkdf2_key: Some(k), combo_len: 32 }
        }
        VERIFIER_11G_1 | VERIFIER_11G_2 => {
            let mut h = Sha1::new().chain_update(password).chain_update(&salt).finalize().to_vec();
            h.resize(24, 0);
            Secrets { hash: h, pbkdf2_key: None, combo_len: 24 }
        }
        VERIFIER_10G => {
            let mut h = hash_10g(user, password).to_vec();
            h.resize(16, 0);
            Secrets { hash: h, pbkdf2_key: None, combo_len: 16 }
        }
        t => return Err(Error::proto(format!("unsupported password verifier type {t:#x}"))),
    })
}

/// Derives the shared key from both decrypted session key halves.
fn combine(c: &Challenge, server: &[u8], client: &[u8], len: usize) -> Result<Vec<u8>> {
    if !c.csk_salt.is_empty() && server.len() != 48 {
        if c.sder_count == 0 || c.sder_count > 10_000_000 || server.len() < len {
            return Err(Error::proto("bad key derivation parameters"));
        }
        let t = hex(&[&client[..len], &server[..len]].concat());
        return Ok(pbkdf2(t.as_bytes(), &unhex(&c.csk_salt)?, c.sder_count, len));
    }
    let n = if len == 16 { 16 } else { 24 };
    if server.len() < 16 + n {
        return Err(Error::proto("session key too short"));
    }
    let x: Vec<u8> = (16..16 + n).map(|i| server[i] ^ client[i]).collect();
    let mut k = Md5::digest(&x[..16]).to_vec();
    if n > 16 {
        k.extend_from_slice(&Md5::digest(&x[16..]));
    }
    k.truncate(len);
    Ok(k)
}

/// Answers the server's challenge.
pub fn respond(c: &Challenge, user: &str, password: &str) -> Result<Response> {
    let s = secrets(c, user, password)?;
    let server = decrypt(&s.hash, &unhex(&c.session_key)?)?;
    let mut client = random(server.len())?;
    while client == server {
        client = random(server.len())?;
    }
    // Servers without the unpadded key exchange use a 40-byte key with PKCS#7 padding, and check
    // the client's padding too.
    if server.len() == 48 && server.ends_with(&[8; 8]) {
        client[40..].fill(8);
    }
    let key = combine(c, &server, &client, s.combo_len)?;
    let speedy_key = match s.pbkdf2_key {
        Some(k) => Some(hex(&encrypt(&key, &[random(16)?, k].concat(), true)[..80])),
        None => None,
    };
    Ok(Response { session_key: hex(&encrypt(&s.hash, &client, false)), password: encrypt_password(&key, password)?, speedy_key, key })
}

/// Encrypts a password under the shared key, behind a random block.
pub fn encrypt_password(key: &[u8], password: &str) -> Result<String> {
    Ok(hex(&encrypt(key, &[random(16)?, password.as_bytes().to_vec()].concat(), true)))
}

/// Checks `AUTH_SVR_RESPONSE`, proving that the server also knows the password verifier.
pub fn verify_server(key: &[u8], response: &[u8]) -> Result<bool> {
    let d = decrypt(key, &unhex(response)?)?;
    Ok(d.get(16..32) == Some(b"SERVER_TO_CLIENT"))
}

/// Server side of the exchange, for tests against a scripted server.
#[doc(hidden)]
pub mod server {
    use super::*;

    /// Returns `(AUTH_PASSWORD plaintext, AUTH_SVR_RESPONSE)`.
    pub fn accept(c: &Challenge, user: &str, password: &str, client_key: &[u8], client_password: &[u8]) -> Result<(String, String)> {
        let s = secrets(c, user, password)?;
        let server = decrypt(&s.hash, &unhex(&c.session_key)?)?;
        let client = decrypt(&s.hash, &unhex(client_key)?)?;
        let key = combine(c, &server, &client, s.combo_len)?;
        let p = decrypt(&key, &unhex(client_password)?)?;
        // A wrong password yields random padding.
        let n = p.len().saturating_sub(*p.last().unwrap_or(&0) as usize);
        let text = String::from_utf8_lossy(p.get(16..n).unwrap_or(&[])).into_owned();
        Ok((text, hex(&encrypt(&key, &[&[7; 16][..], b"SERVER_TO_CLIENT"].concat(), true))))
    }
    pub fn challenge(verifier_type: u32, user: &str, password: &str) -> Challenge {
        let mut c = Challenge { verifier_type, verifier_data: b"0102030405060708090A".to_vec(), vgen_count: 64, sder_count: 3, ..Default::default() };
        let n = match verifier_type {
            VERIFIER_12C => {
                c.csk_salt = b"A0A1A2A3A4A5A6A7A8A9AAABACADAEAF".to_vec();
                32
            }
            VERIFIER_10G => 32,
            _ => 48,
        };
        let s = secrets(&c, user, password).unwrap();
        c.session_key = hex(&encrypt(&s.hash, &random(n).unwrap(), false)).into_bytes();
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_10g_hashes() {
        // Published default-account hashes.
        assert_eq!(hex(&hash_10g("SCOTT", "TIGER")), "F894844C34402B67");
        assert_eq!(hex(&hash_10g("system", "manager")), "D4DF7931AB130E37");
    }

    #[test]
    fn pbkdf2_vector() {
        // Widely published PBKDF2-HMAC-SHA512 test vector.
        assert_eq!(hex(&pbkdf2(b"password", b"salt", 1, 64)), "867F70CF1ADE02CFF3752599A3A53DC4AF34C7A669815AE5D513554E1C8CF252C02D470A285A0501BAD999BFE943C08F050235D7D68B1DA55E63F73B60A57FCE");
    }

    #[test]
    fn every_verifier_completes_the_exchange() {
        for t in [VERIFIER_10G, VERIFIER_11G_1, VERIFIER_11G_2, VERIFIER_12C] {
            let c = server::challenge(t, "SCOTT", "tiger");
            let r = respond(&c, "SCOTT", "tiger").unwrap();
            let (pw, proof) = server::accept(&c, "SCOTT", "tiger", r.session_key.as_bytes(), r.password.as_bytes()).unwrap();
            assert_eq!(pw, "tiger", "verifier {t:#x}");
            assert!(verify_server(&r.key, proof.as_bytes()).unwrap());
            assert!(!verify_server(&[9; 24], proof.as_bytes()).unwrap());
            assert_eq!(r.speedy_key.is_some(), t == VERIFIER_12C);
        }
    }

    #[test]
    fn hostile_challenges_are_errors() {
        let mut c = server::challenge(VERIFIER_11G_2, "U", "p");
        c.session_key = b"00".to_vec();
        assert!(respond(&c, "U", "p").is_err());
        c.session_key = b"zz".to_vec();
        assert!(respond(&c, "U", "p").is_err());
        c.verifier_type = 1;
        assert!(respond(&c, "U", "p").is_err());
        let mut c = server::challenge(VERIFIER_12C, "U", "p");
        c.vgen_count = u32::MAX;
        assert!(respond(&c, "U", "p").is_err());
    }
}
