#![cfg(feature = "desktop")]
//! Exercise the real room HTTP + WS boundary in an empty, paused workspace.
//! Neither the installed room nor provider processes are part of this test.
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use zerocollab::{
    board::Board,
    session::{Session, Source},
};

const HOST: &str = r#"
import os,socket,sys,threading
from pathlib import Path
sys.path.insert(0,'src')
import uvicorn
from zerocollab.api import app
from zerocollab.runtime import room_runtime
from zerocollab.storage import project_registry
root=Path(sys.argv[1])
sock=socket.socket()
sock.bind(('127.0.0.1',0))
port=sock.getsockname()[1]
cfg={'server':{'host':'127.0.0.1','port':port,'data_dir':str(root/'data')},
     'images':{'upload_dir':str(root/'uploads')},'agents':{},
     'runtime':{'managed_updates':False,'automatic_tool_approvals':False}}
app.configure(cfg,session_token='native-fixture-01',sessions=None)
rt=room_runtime.install(app)
rt.paused=True
rt.identity=project_registry.create_project(rt,'Native test')['id']
rt.project_room.use_project(rt.identity)
# Keep one known hard-to-round timestamp on the server. Check both sides
# of the comparison with a stale update followed by the exact revision.
original=rt.project_room.task
def precise_task(*args,**kw):
    result=original(*args,**kw)
    if kw.get('action')=='create':
        row=next(v for v in rt.project_room.state['tasks'] if v['id']==result['id'])
        row['updated']=1798000000.0000021
        result['updated']=row['updated']
    return result
rt.project_room.task=precise_task
assert not rt.running and not rt.states
class Host(uvicorn.Server):
    async def startup(self,*a,**kw):
        await super().startup(*a,**kw)
        print('ready',port,flush=True)
server=Host(uvicorn.Config(app.app,host='127.0.0.1',port=port,log_level='error',access_log=False,lifespan='off'))
def stop():
    sys.stdin.readline()
    server.should_exit=True
threading.Thread(target=stop,daemon=True).start()
server.run(sockets=[sock])
assert not rt.running and not rt.states
assert len(rt.project_room.state['tasks'])==1
"#;

#[test]
fn transport_preserves_task_revisions() {
    // The Python host uses epoch seconds as a version. A one-bit drift can
    // invalidate an otherwise current task or alias a different revision.
    let epoch = 1_798_000_000.0_f64.to_bits();
    for i in 0..65536 {
        let stamp = f64::from_bits(epoch + i);
        let message = stamp.to_string();
        let read: serde_json::Value = serde_json::from_str(&message).unwrap();
        assert_eq!(
            read.as_f64().unwrap().to_bits(),
            stamp.to_bits(),
            "round trip of {message}"
        );
    }
}

#[test]
#[ignore = "requires the ZeroCollab development environment"]
fn managed() {
    let dir = tempfile::tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let python = root.join(if cfg!(windows) {
        ".venv/Scripts/python.exe"
    } else {
        ".venv/bin/python"
    });
    let mut host = Command::new(python)
        .args(["-I", "-B", "-u", "-c", HOST])
        .arg(dir.path())
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(host.stdout.take().unwrap());
    let mut line = String::new();
    let port = loop {
        line.clear();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if let Some(s) = line.strip_prefix("ready ") {
            break s.trim().parse().unwrap();
        }
    };
    let session = Session::start(
        Source::Hosted {
            port,
            token: "native-fixture-01".into(),
        },
        eframe::egui::Context::default(),
    );
    let recv = |kind: &str| {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let v = session
                .incoming
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap();
            assert_ne!(v["type"], "offline", "{v}");
            if v["type"] == kind {
                return v;
            }
            if matches!(v["type"].as_str(), Some("refused" | "saved")) {
                panic!("expected {kind}, received {v}")
            }
        }
    };
    let status = recv("runtime_state");
    assert_eq!(status["data"]["paused"], true);
    let settings = recv("settings");
    let room = recv("project_state");
    let data = &room["data"];
    let mut board = Board::default();
    board.reset(data.clone()).unwrap();
    let project = data["project_id"].clone();
    assert_eq!(recv("scene")["data"]["project_id"], project);
    let view = json!({"project_id":project,"stream_id":board.stream,"rev":board.revision});
    let mut create =
        json!({"action":"create","title":"Read the claim","priority":1,"native_view":view});
    create["native_view"]["project_id"] = json!("wrong");
    session.submit(create.clone()).unwrap();
    assert_eq!(recv("refused")["type"], "refused");
    create["native_view"] = view;
    session.submit(create).unwrap();
    let id = recv("saved")["id"].clone();
    let changed = recv("project_state")["data"].clone();
    board.reset(changed).unwrap();
    assert_eq!(board.all.len(), 1);
    assert_eq!(board.all[id.as_str().unwrap()].priority, 1);
    let mut note = json!({"action":"update","task_id":id,"update":"Local test only",
        "native_view":{"project_id":project,"stream_id":board.stream,"rev":board.revision,"updated":0}});
    session.submit(note.clone()).unwrap();
    recv("refused");
    note["native_view"]["updated"] = board.all[id.as_str().unwrap()].data["updated"].clone();
    session.submit(note).unwrap();
    recv("saved");
    let channel = &settings["data"]["last_session"];
    assert!(channel.is_string());
    session.submit(json!({"action":"message","project_id":project,"channel":channel,"update":"Private fixture receipt"})).unwrap();
    assert_eq!(recv("saved")["action"], "message");
    session.submit(json!({"action":"management"})).unwrap();
    let admin = recv("management");
    assert_eq!(admin["data"]["audit"]["project_id"], project);
    assert!(
        admin["data"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "room_task"),
        "{admin}"
    );
    for (identity, wake) in [
        (json!("other"), 0),
        (project.clone(), 0),
        (project.clone(), 1),
    ] {
        session.submit(json!({"action":"control","op":"limits","project":identity,"body":{"ready_task_wakes":wake}})).unwrap();
        recv(if identity == project {
            "control_saved"
        } else {
            "room_error"
        });
        let runtime = recv("runtime_state");
        assert_eq!(
            runtime["data"]["limits"]["ready_task_wakes"],
            if identity == project { wake } else { 1 }
        );
        recv("management");
    }
    drop(session);
    host.stdin.take().unwrap().write_all(b"quit\n").unwrap();
    assert!(host.wait().unwrap().success());
}
