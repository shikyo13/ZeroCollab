//! Transport for a single ZeroCollab run in a local project or loopback host.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use std::{net::SocketAddr, time::Duration};
use ureq::Agent;

pub struct Room {
    agent: Agent,
    root: String,
    secret: String,
}

impl Room {
    pub fn local(root: &str, secret: String) -> Result<Self> {
        let addr: SocketAddr = root
            .strip_prefix("http://")
            .context("Expected a local room URL")?
            .parse()
            .context("Expected numeric loopback:port")?;
        ensure!(addr.ip().is_loopback(), "Local room required");
        ensure!(
            addr.port() != 0 && !secret.is_empty() && secret.bytes().all(|c| c.is_ascii_graphic()),
            "Invalid room settings"
        );
        let agent = Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .max_idle_connections(1)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .into();
        Ok(Self {
            agent,
            root: format!("http://{addr}"),
            secret,
        })
    }

    fn url(&self, path: &str) -> Result<String> {
        ensure!(
            path.starts_with('/')
                && !path.starts_with("//")
                && !path.contains(['\\', '\n', '\r', '#']),
            "Invalid room route"
        );
        Ok(format!("{}{path}", self.root))
    }

    fn decode(mut r: ureq::http::Response<ureq::Body>) -> Result<V> {
        let status = r.status().as_u16();
        let body = r.body_mut().with_config().limit(u64::MAX).read_to_vec()?;
        if status != 200 {
            let v = serde_json::from_slice::<V>(&body).unwrap_or_default();
            if let Some(s) = v["error"].as_str().filter(|s| !s.is_empty()) {
                bail!("{s}")
            }
            bail!("Room request failed (HTTP {status})");
        }
        serde_json::from_slice(&body).context("Room returned invalid JSON")
    }

    pub fn post_bytes(&self, path: &str, kind: &str, data: &[u8], seconds: u64) -> Result<V> {
        let r = self
            .agent
            .post(self.url(path)?)
            .config()
            .timeout_global((seconds != 0).then(|| Duration::from_secs(seconds)))
            .build()
            .header("X-Session-Token", &self.secret)
            .content_type(kind)
            .send(data)
            .context("Room call interrupted. Check its outcome before retrying.")?;
        Self::decode(r)
    }

    pub fn post(&self, path: &str, data: &V, seconds: u64) -> Result<V> {
        self.post_bytes(
            path,
            "application/json",
            &serde_json::to_vec(data)?,
            seconds,
        )
    }

    pub fn get(&self, path: &str) -> Result<V> {
        Self::decode(
            self.agent
                .get(self.url(path)?)
                .header("X-Session-Token", &self.secret)
                .call()?,
        )
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn browser_frame(&self, path: &str) -> Result<Vec<u8>> {
        let query = path
            .strip_prefix("/api/runtime/browser/frame?project=")
            .context("Unexpected preview path")?;
        ensure!(
            !query.is_empty()
                && query.split_once("&page=").map_or_else(
                    || query
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)),
                    |(p, v)| !p.is_empty()
                        && !v.is_empty()
                        && p.bytes()
                            .chain(v.bytes())
                            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
                ),
            "Invalid preview target"
        );
        let mut response = self
            .agent
            .get(self.url(path)?)
            .header("X-Session-Token", &self.secret)
            .call()?;
        ensure!(response.status().as_u16() == 200, "Preview unavailable");
        Ok(response
            .body_mut()
            .with_config()
            .limit(u64::MAX)
            .read_to_vec()?)
    }

    pub fn download(&self, name: &str) -> Result<Vec<u8>> {
        ensure!(
            !name.is_empty()
                && !name.starts_with('.')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "Invalid upload name"
        );
        let mut r = self
            .agent
            .get(format!("{}/uploads/{name}", self.root))
            .call()?;
        ensure!(r.status().as_u16() == 200, "Image unavailable");
        Ok(r.body_mut().with_config().limit(u64::MAX).read_to_vec()?)
    }

    pub fn upload(&self, name: &str, kind: &str, bytes: &[u8]) -> Result<String> {
        // Preserve the file name but never let it become a second multipart header.
        ensure!(
            !name.contains(['\r', '\n', '"', '\\', '/']),
            "Invalid screenshot name"
        );
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(|_| anyhow::anyhow!("Randomness unavailable"))?;
        let boundary = format!("zc-{:032x}", u128::from_le_bytes(nonce));
        let mut body=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: image/{kind}\r\n\r\n").into_bytes();
        body.reserve(bytes.len() + 64);
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let response = self.post_bytes(
            "/api/upload",
            &format!("multipart/form-data; boundary={boundary}"),
            &body,
            30,
        )?;
        Ok(response["url"]
            .as_str()
            .context("Missing upload URL")?
            .into())
    }
}

// Temporary on the provider computer for one paired turn. The same MCP
// binary can use the owning project's tools without copying its database
// or accepting a host-supplied filesystem path.
#[cfg(feature = "desktop")]
pub fn is_relay(path: &std::path::Path) -> bool {
    path.file_name() == Some(std::ffi::OsStr::new("turn.zc-relay"))
}

#[cfg(feature = "desktop")]
pub(crate) fn relay_call(path: &std::path::Path, name: &str, args: &V) -> Result<V> {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.execute(
        "INSERT INTO calls(name,args) VALUES(?1,?2)",
        rusqlite::params![name, args.to_string()],
    )?;
    let id = db.last_insert_rowid();
    let mut query = db.prepare("SELECT reply FROM calls WHERE id=?1")?;
    loop {
        let reply: Option<String> = query.query_row([id], |r| r.get(0))?;
        if let Some(raw) = reply {
            let body: V = serde_json::from_str(&raw)?;
            if let Some(msg) = body["error"].as_str() {
                bail!("{msg}")
            }
            return body.get("result").cloned().context("Missing room response");
        }
        ensure!(path.exists(), "The worker disconnected");
        std::thread::park_timeout(Duration::from_millis(20));
    }
}

pub enum Run {
    Loopback {
        room: Room,
        route: String,
    },
    #[cfg(feature = "desktop")]
    Project {
        path: std::path::PathBuf,
        token: String,
    },
}
impl Run {
    pub fn project(&self) -> bool {
        match self {
            Self::Loopback { .. } => false,
            #[cfg(feature = "desktop")]
            Self::Project { .. } => true,
        }
    }
    pub fn loopback(&self) -> Result<&Room> {
        match self {
            Self::Loopback { room, .. } => Ok(room),
            #[cfg(feature = "desktop")]
            Self::Project { .. } => bail!("Use project materials"),
        }
    }
    pub fn from_env() -> Result<Self> {
        #[cfg(feature = "desktop")]
        if let Some(path) = std::env::var_os("ZEROCOLLAB_JOURNAL") {
            return Ok(Self::Project {
                path: path.into(),
                token: std::env::var("ZEROCOLLAB_TURN")
                    .context("Run from an active project turn")?,
            });
        }
        let root = std::env::var("AGENT_ROOM_URL")?;
        let secret = std::env::var("AGENT_ROOM_SESSION_TOKEN")?;
        let run = std::env::var("AGENT_ROOM_RUN_ID")?;
        ensure!(
            !run.is_empty()
                && run
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'),
            "Invalid run identifier"
        );
        Ok(Self::Loopback {
            room: Room::local(&root, secret)?,
            route: format!("/api/runtime/coordination/{run}"),
        })
    }
    pub fn send(&self, name: &str, args: &V, seconds: u64) -> Result<V> {
        match self {
            Self::Loopback { room, route } => {
                room.post(route, &json!({"tool":name,"arguments":args}), seconds)
            }
            #[cfg(feature = "desktop")]
            Self::Project { path, .. } if is_relay(path) => relay_call(path, name, args),
            #[cfg(feature = "desktop")]
            Self::Project { path, token } => {
                crate::workspace::room::agent::call(path, token, name, args)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_injected_origins() {
        for u in [
            "http://host:8000",
            "http://127.0.0.1:80@remote",
            "http://127.0.0.1:7000/",
            "http://127.0.0.1:0",
            "http://192.0.2.1:7000",
        ] {
            assert!(Room::local(u, "TEST".into()).is_err());
        }
        assert!(Room::local("http://127.0.0.1:5600", "x\r\nx".into()).is_err());
        assert!(Room::local("http://127.0.0.1:5600", "TEST".into()).is_ok());
    }
}
