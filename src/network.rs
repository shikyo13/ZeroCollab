//! A single-use encrypted worker. A fresh TLS identity and a separate random
//! bearer secret are shared out of band. There is no discovery or background
//! listener. Never persist the invitation in a project, receipt, or error.
use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};
use std::{
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    time::Instant,
};

const HANDSHAKE: Duration = Duration::from_secs(8);
const NAME: &str = "worker.zerocollab.invalid";
fn private(addr: SocketAddr) -> bool {
    match addr.ip() {
        IpAddr::V4(ip) => {
            ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || (ip.to_bits() >> 22) == (0x6440_0000u32 >> 22)
        }
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_loopback() || ip.is_unicast_link_local(),
    }
}
fn setup(sock: &TcpStream) -> Result<()> {
    sock.set_read_timeout(Some(Duration::from_millis(350)))?;
    sock.set_write_timeout(Some(HANDSHAKE))?;
    sock.set_nodelay(true)?;
    Ok(())
}
fn packet(io: &mut impl Write, bytes: &[u8]) -> Result<()> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= MAX_FRAME,
        "Invalid packet size"
    );
    io.write_all(&(bytes.len() as u32).to_be_bytes())?;
    io.write_all(bytes)?;
    io.flush()?;
    Ok(())
}
fn receive(io: &mut impl Read, limit: usize, stop: &AtomicBool, wait: Duration) -> Result<Vec<u8>> {
    let until = Instant::now().checked_add(wait);
    let mut fill = |mut buf: &mut [u8]| -> Result<()> {
        while !buf.is_empty() {
            ensure!(!stop.load(Ordering::Acquire), "Stopped");
            ensure!(
                until.is_none_or(|t| Instant::now() < t),
                "Network worker timeout"
            );
            match io.read(buf) {
                Ok(0) => bail!("Network session closed"),
                Ok(n) => buf = &mut buf[n..],
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    };
    let mut len = [0; 4];
    fill(&mut len)?;
    let n = u32::from_be_bytes(len) as usize;
    ensure!((1..=limit).contains(&n), "Invalid worker packet size");
    let mut buf = Vec::new();
    while buf.len() < n {
        let start = buf.len();
        buf.resize((start + 65536).min(n), 0);
        fill(&mut buf[start..])?;
    }
    Ok(buf)
}
pub struct Peer(StreamOwned<ClientConnection, TcpStream>);
impl Peer {
    pub(super) fn connect(code: &str, stop: &AtomicBool) -> Result<Self> {
        ensure!(code.len() <= 2048, "Invalid invitation length");
        let mut fields = code.trim().split('|');
        let (Some("zc1"), Some(target), Some(pin), Some(secret), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            bail!("Paste a complete one-time invitation")
        };
        let target: SocketAddr = target.parse().context("Invalid private endpoint")?;
        ensure!(
            private(target) && target.port() >= 1024,
            "Use a private worker address and port above 1023"
        );
        let secret = B64.decode(secret)?;
        ensure!(secret.len() == 32, "Invalid invitation");
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(B64.decode(pin)?))?;
        let config = ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let sock = TcpStream::connect_timeout(&target, HANDSHAKE)
            .context("Could not reach the invited worker")?;
        setup(&sock)?;
        let client = ClientConnection::new(Arc::new(config), NAME.try_into()?)?;
        let mut tls = StreamOwned::new(client, sock);
        packet(&mut tls, &secret)?;
        ensure!(
            receive(&mut tls, 32, stop, HANDSHAKE)? == b"READY",
            "Worker did not accept invitation"
        );
        Ok(Self(tls))
    }
    pub(super) fn turn(&mut self, request: &V, stop: &AtomicBool) -> Result<V> {
        packet(&mut self.0, &serde_json::to_vec(request)?)?;
        let response: V =
            serde_json::from_slice(&receive(&mut self.0, MAX_FRAME, stop, Duration::MAX)?)?;
        Ok(response)
    }
    pub(super) fn finish(&mut self) {
        let _ = packet(&mut self.0, b"COMMITTED");
        self.0.conn.send_close_notify();
        let _ = self.0.flush();
    }
}
pub(crate) fn serve<F, G>(address: SocketAddr, announce: F, invoke: G) -> Result<()>
where
    F: FnOnce(String),
    G: Fn(&V, &AtomicBool, Option<&std::path::Path>) -> Result<V> + Sync,
{
    ensure!(
        private(address) && (address.port() == 0 || address.port() >= 1024),
        "Bind a private IP address with port 0 or a port above 1023"
    );
    let cert = rcgen::generate_simple_self_signed(vec![NAME.into()])?;
    let der = cert.cert.der().clone();
    let key = PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der());
    let tls = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_no_client_auth()
    .with_single_cert(vec![der.clone()], key.into())?;
    let listener = TcpListener::bind(address)?;
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|_| anyhow::anyhow!("Random generation failed"))?;
    announce(format!(
        "zc1|{}|{}|{}",
        listener.local_addr()?,
        B64.encode(der),
        B64.encode(secret)
    ));
    listener.set_nonblocking(true)?;
    let start = Instant::now();
    let sock = loop {
        ensure!(
            start.elapsed() < Duration::from_secs(180),
            "Unused invitation expired"
        );
        match listener.accept() {
            Ok((sock, peer)) if private(peer) => break sock,
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::park_timeout(Duration::from_millis(100))
            }
            Err(e) => return Err(e.into()),
        }
    };
    drop(listener);
    sock.set_nonblocking(false)?;
    setup(&sock)?;
    let mut tls = StreamOwned::new(ServerConnection::new(Arc::new(tls))?, sock);
    let stop = AtomicBool::new(false);
    let token = receive(&mut tls, 32, &stop, HANDSHAKE)?;
    ensure!(
        token.len() == 32 && token.iter().zip(secret).fold(0u8, |x, (a, b)| x | (a ^ b)) == 0,
        "Invalid invitation"
    );
    packet(&mut tls, b"READY")?;
    for seq in 0u64.. {
        let data = receive(&mut tls, MAX_FRAME, &stop, Duration::MAX)?;
        if data == b"COMMITTED" {
            return Ok(());
        }
        let req: V = serde_json::from_slice(&data)?;
        ensure!(
            req["seq"] == seq
                && req["version"] == 2
                && req["prompt"]
                    .as_str()
                    .is_some_and(|p| p.starts_with("ZeroCollab team\nNative room.")),
            "Invalid or out of order turn"
        );
        tls.sock.set_nonblocking(true)?;
        let result = dispatch(&req, &stop, &invoke, |callback| {
            if let Some(value) = callback {
                tls.sock.set_nonblocking(false)?;
                packet(&mut tls, &serde_json::to_vec(value)?)?;
                let answer =
                    serde_json::from_slice(&receive(&mut tls, MAX_FRAME, &stop, Duration::MAX)?)?;
                tls.sock.set_nonblocking(true)?;
                return Ok(answer);
            }
            // Process TLS maintenance (including KeyUpdate) before deciding
            // whether a peer closed or sent an out-of-order application byte.
            match tls.read(&mut [0]) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    Ok(V::Null)
                }
                _ => bail!("Session ended during provider turn"),
            }
        });
        tls.sock.set_nonblocking(false)?;
        let response = result.unwrap_or_else(|e| json!({"error":e.to_string()}));
        packet(&mut tls, &serde_json::to_vec(&response)?)?;
    }
    bail!("Session exhausted")
}

pub fn host(address: &str) -> Result<()> {
    serve(
        address.parse()?,
        |code| {
            eprintln!(
                "Paste this private invitation in Team session within 3 minutes. A trusted project can run signed-in agents with full tools on this computer."
            );
            println!("{code}");
            let _ = std::io::stdout().flush();
        },
        providers::paired,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_update_during_a_paired_turn() -> Result<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            serve(
                "127.0.0.1:0".parse().unwrap(),
                |code| tx.send(code).unwrap(),
                |_, stop, _| {
                    // Hold the turn through several worker checks for disconnect.
                    let start = Instant::now();
                    while !stop.load(Ordering::Acquire)
                        && start.elapsed() < Duration::from_millis(300)
                    {
                        std::thread::park_timeout(Duration::from_millis(20));
                    }
                    Ok(json!({"value":42}))
                },
            )
        });
        let stop = AtomicBool::new(false);
        let mut peer = Peer::connect(&rx.recv()?, &stop)?;
        let turn = json!({"seq":0,"room_tools":1,"version":2,"prompt":"ZeroCollab team\nNative room. rotation"});
        packet(&mut peer.0, &serde_json::to_vec(&turn)?)?;
        peer.0.conn.refresh_traffic_keys()?;
        peer.0.flush()?;
        let result: V =
            serde_json::from_slice(&receive(&mut peer.0, MAX_FRAME, &stop, HANDSHAKE)?)?;
        peer.finish();
        server.join().unwrap()?;
        assert_eq!(result, json!({"value":42}));
        Ok(())
    }
    #[test]
    fn real_tls_pair_bad_ticket_wrong_order_and_commit() -> Result<()> {
        assert!(private("100.80.1.1:64531".parse()?));
        assert!(!private("100.128.1.1:64531".parse()?));
        for trial in 0..4 {
            let (tx, rx) = std::sync::mpsc::channel();
            let server = std::thread::spawn(move || {
                serve(
                    "127.0.0.1:0".parse().unwrap(),
                    |v| tx.send(v).unwrap(),
                    |v, _, _| {
                        if v["seq"] == 0 {
                            bail!("Quota exhausted")
                        } else {
                            Ok(json!({"echo":v["seq"]}))
                        }
                    },
                )
            });
            let code = rx.recv_timeout(Duration::from_secs(3))?;
            let stop = AtomicBool::new(false);
            let mut parts = code.split('|').map(str::to_owned).collect::<Vec<_>>();
            if trial == 1 {
                parts[3] = B64.encode([0; 32]);
            }
            if trial == 2 {
                parts[2] = B64.encode(
                    rcgen::generate_simple_self_signed(vec![NAME.into()])?
                        .cert
                        .der(),
                );
            }
            let peer = Peer::connect(&parts.join("|"), &stop);
            if trial == 0 || trial == 3 {
                let mut peer = peer?;
                for i in 0..2 {
                    let reply=peer.turn(&json!({"seq":i+trial,"version":2,"prompt":"ZeroCollab team\nNative room. sample"}),&stop);
                    if trial == 3 {
                        assert!(reply.is_err());
                        break;
                    }
                    let reply = reply?;
                    if i == 0 {
                        assert_eq!(reply["error"], "Quota exhausted");
                    } else {
                        assert_eq!(reply["echo"], i);
                    }
                }
                peer.finish();
            } else {
                assert!(peer.is_err())
            }
            assert_eq!(server.join().unwrap().is_ok(), trial == 0);
            assert!(Peer::connect(&code, &stop).is_err());
        }
        Ok(())
    }
}
