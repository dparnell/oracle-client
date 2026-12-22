//! TCPS against a local TLS server. The certificate in `tests/data` was made for this test only.
#![cfg(feature = "tls")]
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use native_tls::{Identity, TlsAcceptor, TlsStream};
use oraclient::net::{descriptor, encode_packet, packet, read_packet, ClientId, Options, Session, TlsOptions};
use oraclient::ttc::codec::Read as _;

fn accept(l: &TcpListener) -> (TcpStream, TlsAcceptor) {
    let id = Identity::from_pkcs12(include_bytes!("data/tls-test-server.p12"), "test").unwrap();
    (l.accept().unwrap().0, TlsAcceptor::new(id).unwrap())
}

fn dial(port: u16, security: &str, tls: TlsOptions) -> oraclient::Result<Session> {
    let d = format!("(DESCRIPTION=(ADDRESS=(PROTOCOL=tcps)(HOST=localhost)(PORT={port}))(CONNECT_DATA=(SERVICE_NAME=x)){security})");
    let id = ClientId { program: "t".into(), machine: "m".into(), os_user: "u".into() };
    let o = Options { timeout: Some(Duration::from_secs(5)), tls, ..Default::default() };
    Session::connect(&descriptor::resolve(&d, None)?, &id, &o).map(|s| s.0)
}

fn trusted() -> TlsOptions {
    TlsOptions { ca_file: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/tls-test-cert.pem").into()), ..Default::default() }
}

#[test]
fn renegotiation_data_and_interrupt() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (tcp, a) = accept(&l);
        let mut s = a.accept(tcp.try_clone().unwrap()).unwrap();
        assert_eq!(read_packet(&mut s).unwrap().kind, packet::CONNECT);
        // The listener hands the socket to another process, which starts TLS afresh.
        s.write_all(&encode_packet(packet::RESEND, 8, &[])).unwrap();
        let mut s: TlsStream<TcpStream> = a.accept(tcp).unwrap();
        assert_eq!(read_packet(&mut s).unwrap().kind, packet::CONNECT);
        let b: Vec<u8> = [314u16, 1, 8192, 32767, 1, 0, 24, 0x400].iter().flat_map(|v| v.to_be_bytes()).collect();
        s.write_all(&encode_packet(packet::ACCEPT, 0, &b)).unwrap();
        assert_eq!(read_packet(&mut s).unwrap().body, [0, 0, 1, 2, 3]);
        // The client is waiting now; its interrupt must get through.
        let m = read_packet(&mut s).unwrap();
        assert_eq!((m.kind, m.body), (packet::MARKER, vec![1, 0, 3]));
        s.write_all(&encode_packet(packet::DATA, 0, &[0, 0, 42])).unwrap();
        let _ = s.read(&mut [0; 64]);
    });
    let mut s = dial(port, "", trusted()).unwrap();
    assert!(s.is_tls());
    s.send(&[1, 2, 3]).unwrap();
    let i = s.interrupter().unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        i.interrupt().unwrap();
    });
    assert_eq!(s.u8().unwrap(), 42);
    s.close();
    server.join().unwrap();
}

#[test]
fn certificates_are_checked() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || loop {
        let (tcp, a) = accept(&l);
        if let Ok(mut s) = a.accept(tcp) {
            let _ = read_packet(&mut s);
            let _ = s.write_all(&encode_packet(packet::REFUSE, 0, b"\0\0\0\x1c(DESCRIPTION=(ERR=12514))  "));
        }
    });
    // Code 12514 shows that TLS itself succeeded.
    let code = |sec: &str, o: TlsOptions| dial(port, sec, o).unwrap_err().code();
    assert_eq!(code("", trusted()), Some(12514));
    assert_eq!(code("", TlsOptions::default()), Some(28860));
    assert_eq!(code("(SECURITY=(SSL_SERVER_CERT_DN=\"CN=localhost, O=oraclient test, C=XX\"))", trusted()), Some(12514));
    assert_eq!(code("(SECURITY=(SSL_SERVER_CERT_DN=\"CN=other\"))", trusted()), Some(29003));

    // The same trust from a wallet directory.
    let dir = std::env::temp_dir().join(format!("oraclient-wallet-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wallet = format!("(SECURITY=(WALLET_LOCATION={}))", dir.display());
    assert!(dial(port, &wallet, TlsOptions::default()).unwrap_err().to_string().contains("neither"));
    std::fs::copy(trusted().ca_file.unwrap(), dir.join("ewallet.pem")).unwrap();
    assert_eq!(code(&wallet, TlsOptions::default()), Some(12514));
    std::fs::remove_dir_all(&dir).unwrap();
    // Tokens never travel in the clear.
    let mut c = oraclient::Config::new("", "", &format!("127.0.0.1:{port}/x"));
    c.token = Some(oraclient::AccessToken::bearer("t"));
    c.connect_timeout = Some(Duration::from_secs(2));
    assert!(c.connect().is_err());
}
