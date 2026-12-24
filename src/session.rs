//! One worker owns storage or a room connection. No disk, socket or process
//! access in the frame callback. A sleeping window cannot stall the room.
use crate::{
    one_window::{OneWindow, Start},
    transport::Room,
    workspace::{Workspace, room},
};
use anyhow::{Context, Result, bail, ensure};
use eframe::egui;
use serde_json::{Value as V, json};
use std::{
    collections::VecDeque,
    io::ErrorKind,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket};

pub enum Source {
    Local(PathBuf),
    Room { path: PathBuf, create: bool },
    Hosted { port: u16, token: String },
}
pub struct Session {
    send: Sender<V>,
    pub incoming: Inbox,
}

// Exactly two endpoints. Complete views may supersede unread views.
// Commands, acknowledgments and errors stay in order.
pub struct Inbox(Arc<Mutex<VecDeque<V>>>);
impl Inbox {
    fn pair() -> (Self, Self) {
        let state = Arc::new(Mutex::new(VecDeque::new()));
        (Self(state.clone()), Self(state))
    }

    // The standalone worker is the only producer. If the last update is
    // unread, send a complete view instead of extending a chain of deltas.
    fn local_base(&self, displayed: i64) -> i64 {
        let queue = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if queue.iter().rev().any(|event| {
            matches!(event["type"].as_str(), Some("project_state" | "project_delta"))
        }) {
            -1
        } else {
            displayed
        }
    }

    fn publish(&self, v: V, room: bool) -> Result<()> {
        ensure!(Arc::strong_count(&self.0) == 2, "Window closed");
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let kind = v["type"].as_str();
        let view = &v["data"];
        // Hosted history can be a page and deltas require their base. A
        // complete view only supersedes one from the same project stream.
        let full = matches!(kind, Some("project_state" | "settings" | "runtime_state"
            | "management" | "scene" | "speech")) && (room || view.is_object())
            || (room && kind == Some("history"))
            || kind == Some("team");
        let replaced = if full {
            let index = q.iter().rposition(|prior| {
                prior["type"] == v["type"]
                    || (kind == Some("project_state") && prior["type"] == "project_delta")
            });
            index.filter(|&i| {
                let previous = &q[i]["data"];
                let local = view["stream_id"] == "native" && view["project_id"] == "local";
                (q[i]["type"] == v["type"] || local)
                    && previous["project_id"] == view["project_id"]
                    && previous["stream_id"] == view["stream_id"]
            }).and_then(|i| q.remove(i))
        } else {
            None
        };
        q.push_back(v);
        drop(q);
        drop(replaced);
        Ok(())
    }

    pub fn try_recv(&self) -> Result<V, mpsc::TryRecvError> {
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        q.pop_front().ok_or_else(|| {
            if Arc::strong_count(&self.0) == 1 {
                mpsc::TryRecvError::Disconnected
            } else {
                mpsc::TryRecvError::Empty
            }
        })
    }
}

#[test]
fn sleeping_window_keeps_latest_views_and_every_receipt() -> Result<()> {
    let (tx, rx) = Inbox::pair();
    let views = [
        "project_state",
        "settings",
        "runtime_state",
        "management",
        "scene",
        "history",
    ];
    for rev in 1..=100 {
        for name in views {
            tx.publish(json!({"type":name, "rev":rev}), true)?;
        }
        tx.publish(json!({"type":"ack","rev":rev}), true)?;
    }
    assert_eq!(rx.0.lock().unwrap().len(), 106);
    for rev in 1..100 {
        assert_eq!(rx.try_recv()?, json!({"type":"ack","rev":rev}));
    }
    for name in views {
        assert_eq!(rx.try_recv()?, json!({"type":name,"rev":100}));
    }
    assert_eq!(rx.try_recv()?, json!({"type":"ack","rev":100}));
    for rev in 1..=80 {
        tx.publish(json!({"type":"project_state","rev":rev}), false)?;
    }
    drop(tx);
    for rev in 1..=80 {
        assert_eq!(rx.try_recv()?["rev"], rev);
    }
    assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    Ok(())
}
#[test]
fn sleeping_local_and_hosted_views_preserve_delta_bases_and_receipts() -> Result<()> {
    for stream in ["native", "hosted"] {
        let (tx, rx) = Inbox::pair();
        let view = |rev: i64| json!({"type":"project_state","data":{"rev":rev,"project_id":"one","stream_id":stream,"tasks":[]}});
        for rev in 1..=100 {
            tx.publish(view(rev), false)?;
            tx.publish(json!({"type":"saved","id":rev}), false)?;
        }
        assert_eq!(rx.0.lock().unwrap().len(), 101);
        tx.publish(json!({"type":"project_delta","data":{"base":100,"rev":101}}), false)?;
        tx.publish(view(102), false)?;
        tx.publish(view(103), false)?;
        tx.publish(json!({"type":"project_state","data":{"project_id":"two","stream_id":stream}}), false)?;
        for rev in 1..100 {
            assert_eq!(rx.try_recv()?["id"], rev);
        }
        assert_eq!(rx.try_recv()?, view(100));
        assert_eq!(rx.try_recv()?["id"], 100);
        assert_eq!(rx.try_recv()?["data"]["base"], 100);
        assert_eq!(rx.try_recv()?, view(103));
        assert_eq!(rx.try_recv()?["data"]["project_id"], "two");
        assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Empty));
    }
    Ok(())
}

#[test]
fn sleeping_standalone_window_receives_the_current_board_and_team() -> Result<()> {
    let (tx, rx) = Inbox::pair();
    for rev in 1..=100 {
        let base = tx.local_base(rev - 1);
        let kind = if base < 0 { "project_state" } else { "project_delta" };
        tx.publish(
            json!({"type":kind,"data":{"project_id":"local","stream_id":"native","rev":rev}}),
            false,
        )?;
        tx.publish(json!({"type":"team","data":{"turn":rev}}), false)?;
        if rev == 1 {
            tx.publish(json!({"type":"saved","id":"card"}), false)?;
        }
    }
    assert_eq!(rx.try_recv()?["id"], "card");
    let board = rx.try_recv()?;
    assert_eq!(board["type"], "project_state");
    assert_eq!(board["data"]["rev"], 100);
    assert_eq!(rx.try_recv()?["data"]["turn"], 100);
    assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Empty));
    assert_eq!(tx.local_base(100), 100);
    Ok(())
}

impl Session {
    /// `place` is what keeps a room to one window.
    pub fn start(source: Source, place: Option<Arc<OneWindow>>, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let (out, incoming) = Inbox::pair();
        let is_room = matches!(&source, Source::Room { .. });
        std::thread::spawn(move || {
            let publish = |v: V| -> Result<()> {
                out.publish(v, is_room)?;
                ctx.request_repaint();
                Ok(())
            };
            let r = match source {
                Source::Room { path, create } => match place.map_or(Start::First, |p| p.take()) {
                    Start::First => room::run(path, create, rx, &publish),
                    Start::Shown => publish(json!({"type":"shown_elsewhere"})),
                    Start::Held => Err(anyhow::anyhow!(room::TAKEN)),
                },
                Source::Local(p) => local(p, rx, &out, &publish),
                Source::Hosted { port, token } => hosted(port, token, rx, &publish),
            };
            if let Err(e) = r {
                let _ = publish(json!({"type":"offline","text":e.to_string()}));
            }
        });
        Self { send: tx, incoming }
    }
    pub fn submit(&self, v: V) -> Result<()> {
        self.send
            .send(v)
            .map_err(|_| anyhow::anyhow!("Room queue unavailable. Your draft was kept."))
    }
}

fn local(
    path: PathBuf,
    rx: Receiver<V>,
    out: &Inbox,
    publish: &impl Fn(V) -> Result<()>,
) -> Result<()> {
    let mut db = Workspace::open(&path)?;
    let mut displayed = -1;
    let mut active: Option<crate::workspace::team::Run> = None;
    loop {
        if let Some(run) = active.as_mut()
            && run.tick(&db, publish)?
        {
            active = None;
        }
        if db.revision()? != displayed {
            let mut snap = db.project_after(out.local_base(displayed))?;
            displayed = snap["rev"].as_i64().context("Invalid room revision")?;
            snap["project_id"] = json!("local");
            snap["stream_id"] = json!("native");
            let mut event = if snap.get("base").is_some() {
                json!({"type":"project_delta"})
            } else {
                snap["project_name"] =
                    json!(path.file_stem().unwrap_or_default().to_string_lossy());
                json!({"type":"project_state"})
            };
            if event["type"] == "project_state" {
                event["run"] = db.run_view("").unwrap_or_else(|_| json!({"invalid":true}));
            }
            event["data"] = snap;
            publish(event)?;
        }
        let cmd = match rx.recv_timeout(Duration::from_millis(if active.is_some() {
            120
        } else {
            1000
        })) {
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                drop(active.take());
                return Ok(());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Ok(v) => v,
        };
        let verb = cmd["action"].as_str().unwrap_or_default();
        if verb == "trail" {
            let id = cmd["task_id"].as_str().unwrap_or_default();
            publish(
                json!({"type":"trail","task_id":id,"data":db.task_history(id)?,"run":db.run_view(id).unwrap_or_else(|_|json!({"invalid":true}))}),
            )?;
            continue;
        }
        if verb == "refresh" {
            displayed = -1;
            continue;
        }
        let rev = cmd["rev"].as_i64().unwrap_or(-1);
        let result = if verb == "team_start" {
            let id = cmd["task_id"].as_str().unwrap_or_default();
            if active.is_some() {
                Err(anyhow::anyhow!("A team run is still active"))
            } else {
                crate::workspace::team::Run::start(
                    &mut db,
                    &path,
                    rev,
                    id,
                    cmd["paired"] == true,
                    cmd["project"].as_str().map(str::to_owned),
                    &cmd["entry"],
                )
                .map(|run| {
                    active = Some(run);
                    id.to_owned()
                })
            }
        } else {
            db.apply(rev, &cmd)
        };
        let reply = match result {
            Ok(id) => json!({"type":"saved","action":verb,"id":id}),
            Err(e) => json!({"type":"refused","text":e.to_string()}),
        };
        publish(reply)?;
    }
}

fn send(sock: &mut WebSocket<TcpStream>, event: V) -> Result<()> {
    sock.send(Message::Text(event.to_string().into()))
        .map_err(|_| {
            anyhow::anyhow!("Room disconnected. Confirm delivery in chat before retrying.")
        })
}

fn publish_state(room: &Room, publish: &impl Fn(V) -> Result<()>) -> Result<()> {
    for (path, kind) in [
        ("/api/runtime", "runtime_state"),
        ("/api/settings", "settings"),
        ("/api/runtime/project-state", "project_state"),
        ("/api/runtime/speech", "speech"),
    ] {
        let mut msg = json!({"type":kind});
        msg["data"] = room.get(path)?;
        let id = if kind == "project_state" {
            msg["data"]["project_id"].as_str().unwrap_or("").to_owned()
        } else {
            String::new()
        };
        publish(msg)?;
        if !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            let live = room.get(&format!("/api/live?project={id}"))?;
            publish(json!({"type":"scene","data":live}))?;
        }
    }
    Ok(())
}

fn admin_state(room: &Room, publish: &impl Fn(V) -> Result<()>) -> Result<()> {
    let audit = room.get("/api/runtime/manager-audit")?;
    let catalog = room.get("/api/runtime/coordination-tools")?;
    let projects = room.get("/api/runtime/projects")?;
    let keys: Vec<_> = catalog["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            v["name"]
                .as_str()
                .or_else(|| v["function"]["name"].as_str())
        })
        .collect();
    publish(
        json!({"type":"management","data":{"audit":audit,"tools":keys,"projects":projects["projects"]}}),
    )
}
fn room_change(room: &Room, data: &V) -> Result<V> {
    let op = data["op"].as_str().unwrap_or("");
    let current = room.get("/api/runtime")?;
    ensure!(
        current["project_id"] == data["project"] && data["project"].is_string(),
        "Active project changed"
    );
    let mut body = data["body"].clone();
    let url = match op {
        "lead" => "/api/runtime/responders".to_owned(),
        "project_add" => "/api/runtime/projects".to_owned(),
        "project_switch" => "/api/runtime/project".to_owned(),
        "checkins" => "/api/runtime/manager-audit".to_owned(),
        "limits" => "/api/runtime/limits".to_owned(),
        "goal" => "/api/runtime/goal".to_owned(),
        "refresh_providers" => "/api/runtime/refresh".to_owned(),
        "review" => "/api/runtime/reviews".to_owned(),
        "followup" => "/api/runtime/followups".to_owned(),
        "stop" | "resume" | "settings" => {
            let name = data["agent"].as_str().context("Select an agent")?;
            ensure!(
                name.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                    && current["agents"][name].is_object(),
                "No such room member"
            );
            if op == "settings" {
                format!("/api/runtime/settings/{name}")
            } else {
                format!("/api/runtime/agent/{name}/{op}")
            }
        }
        _ => bail!("Unsupported room control"),
    };
    if op == "checkins" {
        body["project_id"] = data["project"].clone();
    }
    room.post(&url, &body, 30)
}
fn hosted(
    port: u16,
    token: String,
    rx: Receiver<V>,
    publish: &impl Fn(V) -> Result<()>,
) -> Result<()> {
    ensure!(
        port != 0
            && (16..=256).contains(&token.len())
            && token
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'),
        "Invalid desktop handoff"
    );
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let io =
        TcpStream::connect_timeout(&addr, Duration::from_secs(4)).context("Room unavailable")?;
    io.set_nodelay(true)?;
    io.set_read_timeout(Some(Duration::from_secs(5)))?;
    io.set_write_timeout(Some(Duration::from_secs(5)))?;
    // Direct URL + already connected numeric socket. Do not follow an HTTP
    // redirect or include token-bearing URLs in diagnostics.
    let (mut sock, _) = tungstenite::client(format!("ws://{addr}/ws?token={token}"), io)
        .map_err(|_| anyhow::anyhow!("Could not establish a private room connection"))?;
    sock.get_mut()
        .set_read_timeout(Some(Duration::from_millis(80)))?;
    let room = Room::local(&format!("http://{addr}"), token.clone())?;
    publish_state(&room, publish)?;
    let mut busy = false;
    let mut last = Instant::now() - Duration::from_secs(6);
    let mut locked = V::Null;
    let mut last_seen = Instant::now();
    let mut pending = None;
    loop {
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Disconnected) => {
                let _ = sock.close(None);
                return Ok(());
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Ok(mut cmd) => {
                let action = cmd["action"].as_str().unwrap_or("").to_owned();
                if action == "composing" {
                    busy = cmd["busy"] == true;
                    last = Instant::now() - Duration::from_secs(6);
                } else if action == "refresh" {
                    publish_state(&room, publish)?;
                } else if action == "ack" {
                    if locked.is_string() && cmd["id"] == locked {
                        busy = cmd["busy"] == true;
                        send(
                            &mut sock,
                            json!({"type":"deployment_prepare_ack","id":locked,"busy":busy}),
                        )?;
                    }
                } else if !locked.is_null() && action != "pause" {
                    publish(
                        json!({"type":"refused","text":"Deployment in progress. Draft kept."}),
                    )?;
                } else if action == "management" {
                    if let Err(e) = admin_state(&room, publish) {
                        publish(json!({"type":"room_error","text":e.to_string()}))?;
                    }
                } else if action == "control" {
                    match room_change(&room, &cmd) {
                        Ok(v) if v.get("error").is_none() => {
                            publish(json!({"type":"control_saved","op":cmd["op"]}))?
                        }
                        Ok(v) => publish(json!({"type":"room_error","text":v["error"]}))?,
                        Err(e) => publish(json!({"type":"room_error","text":e.to_string()}))?,
                    }
                    publish_state(&room, publish)?;
                    if let Err(e) = admin_state(&room, publish) {
                        publish(json!({"type":"room_error","text":e.to_string()}))?;
                    }
                } else if action == "message" {
                    if pending.is_some() {
                        publish(
                            json!({"type":"refused","text":"The previous delivery has no receipt yet."}),
                        )?;
                        continue;
                    }
                    let key = crate::workspace::nonce()?;
                    send(
                        &mut sock,
                        json!({"type":"message","request_id":key,"text":cmd["update"],"project_id":cmd["project_id"],"channel":cmd["channel"]}),
                    )?;
                    pending = Some(key);
                } else {
                    let route = match &*action {
                        "pause" => "/api/runtime/stop",
                        "resume" => "/api/runtime/resume",
                        "create" | "update" | "accept" | "release" | "delegate" | "claim" => {
                            "/api/runtime/tasks"
                        }
                        _ => bail!("Unknown desktop operation"),
                    };
                    let result = room.post(route, &cmd.take(), 15);
                    match result {
                        Ok(v) if v.get("error").is_none() => {
                            publish(json!({"type":"saved","action":action,"id":v["id"]}))?
                        }
                        Ok(v) => publish(json!({"type":"refused","text":v["error"]}))?,
                        Err(e) => publish(json!({"type":"refused","text":e.to_string()}))?,
                    }
                    publish_state(&room, publish)?;
                }
            }
        }
        if last.elapsed() > Duration::from_secs(4) {
            send(
                &mut sock,
                json!({"type":"ui_composing","busy":busy||pending.is_some()}),
            )?;
            send(&mut sock, json!({"type":"ping","id":"native"}))?;
            last = Instant::now();
        }
        if last_seen.elapsed() > Duration::from_secs(22) {
            bail!("Room is no longer responding. Reopen from ZeroCollab.")
        }
        let msg = match sock.read() {
            Ok(m) => m,
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                continue;
            }
            Err(_) => bail!("Room closed. Reopen from ZeroCollab."),
        };
        last_seen = Instant::now();
        match msg {
            Message::Close(_) => bail!("Room closed. Reopen from ZeroCollab."),
            Message::Text(data) => {
                let value: V = serde_json::from_str(&data).context("Invalid room frame")?;
                match value["type"].as_str().unwrap_or_default() {
                    "message_result" => {
                        if pending.is_some() && value["request_id"].as_str() == pending.as_deref() {
                            pending = None;
                            if value["status"] == "accepted" {
                                publish(json!({"type":"saved","action":"message"}))?
                            } else {
                                publish(json!({"type":"refused","text":value["text"]}))?
                            }
                        }
                    }
                    "deployment_prepare" | "deployment_state" => {
                        locked = value["id"].clone();
                        publish(value)?
                    }
                    "deployment_release" if value["id"] == locked => {
                        locked = V::Null;
                        publish(value)?
                    }
                    "live"
                    | "message"
                    | "clear"
                    | "runtime_state"
                    | "settings"
                    | "project_delta"
                    | "project_state"
                    | "runtime_tool"
                    | "runtime_usage"
                    | "runtime_focus"
                    | "runtime_draft"
                    | "runtime_message_end"
                    | "runtime_end"
                    | "runtime_start" => publish(value)?,
                    "history" => publish(value)?,
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
