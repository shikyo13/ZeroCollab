//! The room owns the browser across short-lived tool clients and provider turns.
//! Only live calls cross this mailbox. Never replay input after a restart.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use std::collections::VecDeque;

#[path = "browser_cdp.rs"]
mod cdp;
#[path = "browser_pages.rs"]
mod pages;

pub(super) const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS browser_calls(id TEXT PRIMARY KEY,token TEXT NOT NULL,args TEXT,reply TEXT);
DELETE FROM browser_calls;
CREATE TRIGGER IF NOT EXISTS end_browser_calls AFTER UPDATE OF token,state ON jobs
WHEN old.token!='' AND (new.token!=old.token OR new.state!='running')
BEGIN DELETE FROM browser_calls WHERE token=old.token; END;
CREATE TRIGGER IF NOT EXISTS remove_browser_calls AFTER DELETE ON jobs WHEN old.token!=''
BEGIN DELETE FROM browser_calls WHERE token=old.token; END;";

// Only poll while an action is outstanding. This is not a deadline.
pub(super) const POLL: Duration = Duration::from_millis(20);

pub(super) fn call(db: &Connection, key: &str, args: &V) -> Result<V> {
    let id = nonce()?;
    let lock = fs::File::open(
        Path::new(db.path().context("Missing project file")?).with_file_name("owner.lock"),
    )?;
    ensure!(db.execute("INSERT INTO browser_calls(id,token,args) SELECT ?1,token,?3 FROM jobs WHERE token=?2 AND state='running'",
        params![id,key,args.to_string()])?==1,"Turn ended");
    let result = (|| -> Result<V> {
        let mut query = db.prepare("SELECT reply FROM browser_calls WHERE id=?1")?;
        loop {
            let row: Option<String> = query
                .query_row([&id], |r| r.get(0))
                .context("Browser call cancelled")?;
            if let Some(raw) = row {
                let reply: V = serde_json::from_str(&raw)?;
                if let Some(error) = reply["error"].as_str() {
                    bail!("{error}")
                }
                return Ok(reply);
            }
            if lock.try_lock_shared().is_ok() {
                bail!("Room closed during browser action")
            }
            thread::park_timeout(POLL);
        }
    })();
    db.execute("DELETE FROM browser_calls WHERE id=?1", [id])?;
    result
}

#[derive(Default)]
struct Session {
    pages: Option<pages::Pages>,
    owner: String,
    turn: String,
}

struct Request {
    id: String,
    token: String,
    actor: String,
    args: V,
}

impl Request {
    fn next(db: &Connection) -> Result<Option<Self>> {
        let row=db.prepare_cached("SELECT b.id,b.token,j.actor,b.args FROM browser_calls b JOIN jobs j ON b.token=j.token
            WHERE j.state='running' AND b.reply IS NULL ORDER BY b.rowid LIMIT 1")?.query_row([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get::<_,String>(3)?))).optional()?;
        row.map(|(id, token, actor, raw)| {
            Ok(Self {
                id,
                token,
                actor,
                args: serde_json::from_str(&raw)?,
            })
        })
        .transpose()
    }
}

impl Session {
    fn release(&mut self) {
        self.owner.clear();
        self.turn.clear();
    }

    fn act(&mut self, request: &Request, stop: Arc<AtomicBool>) -> Result<V> {
        let args = &request.args;
        let action = text(args, "action");
        let user = request.id.is_empty();
        let observe = matches!(action, "status" | "inspect" | "screenshot" | "view");
        if !observe {
            ensure!(
                user || self.owner.is_empty() || self.turn == request.token,
                "{} controls this browser",
                self.owner
            );
            if action == "release" || action == "stop" {
                self.release();
            } else {
                self.owner.clone_from(&request.actor);
                self.turn.clone_from(&request.token);
            }
        }
        if action == "stop" || self.pages.as_mut().is_some_and(|p| !p.cdp.alive()) {
            self.pages = None;
        }
        if matches!(action, "open" | "new_page") && self.pages.is_none() {
            ensure!(text(args, "page").is_empty(), "That page was closed");
            self.pages = Some(pages::Pages::start(stop)?);
        }
        let op = if matches!(action, "claim" | "release" | "stop") {
            "status"
        } else {
            action
        };
        let mut answer = if let Some(pages) = self.pages.as_mut() {
            pages.act(op, args)?
        } else {
            ensure!(matches!(op, "status" | "view"), "Open a page first");
            json!({"running":false,"pages":[]})
        };
        answer["owner"] = json!(self.owner);
        answer["action"] = json!(action);
        Ok(answer)
    }
}

fn active(db: &Connection, key: &str) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM jobs WHERE state='running' AND token=?1)")?
        .query_row([key], |r| r.get(0))?)
}

fn save_capture(db: &Connection, request: &Request, answer: &mut V) -> Result<()> {
    let Some(image) = answer["image"].as_str() else {
        return Ok(());
    };
    let bytes = B64.decode(image)?;
    let attachment = json!({"name":"screenshot.jpg","encoded":image,"kind":"image","size":bytes.len(),"hash":format!("{:x}",Sha256::digest(&bytes))});
    if request.id.is_empty() {
        answer["attachment"] = attachment;
        return Ok(());
    }
    let (task,channel):(String,String)=db.query_row("SELECT task,coalesce(nullif(json_extract(info,'$.channel'),''),(SELECT id FROM channels WHERE closed=0 ORDER BY rowid LIMIT 1)) FROM jobs WHERE token=?1 AND state='running'",[&request.token],|r|Ok((r.get(0)?,r.get(1)?)))?;
    post(
        db,
        &channel,
        &request.actor,
        text(answer, "title"),
        &task,
        "screenshot",
    )?;
    let id = db.last_insert_rowid();
    materials::attach(
        db,
        id,
        &json!({"attachment":attachment}),
        &mut String::new(),
    )?;
    let url = format!("/uploads/{id}");
    activity(db, &task, &request.actor, "screenshot", &url)?;
    answer["image_url"] = json!(url);
    answer["post"] = json!(id);
    Ok(())
}

struct Running {
    request: Request,
    thread: thread::JoinHandle<(Session, V)>,
}

#[derive(Default)]
pub(super) struct Desk {
    session: Session,
    queue: VecDeque<Request>,
    running: Option<Running>,
    finished: Option<(Request, V)>,
    stop: Arc<AtomicBool>,
    // Set when a turn ended during its own action. Cancelling that action
    // must not close the browser the owner and other agents are using.
    turn_cancelled: bool,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(run) = self.running.take() {
            let _ = run.thread.join();
        }
    }
}

impl Desk {
    pub(super) fn open(&self) -> bool {
        self.session.pages.is_some() || self.pending()
    }
    pub(super) fn pending(&self) -> bool {
        self.running.is_some() || self.finished.is_some() || !self.queue.is_empty()
    }
    pub(super) fn user(&mut self, args: V) {
        if args["action"] == "stop" {
            self.stop.store(true, Ordering::Release);
            self.queue.clear();
        }
        self.queue.push_back(Request {
            id: String::new(),
            token: String::new(),
            actor: "user".into(),
            args,
        });
    }

    pub(super) fn tick(
        &mut self,
        db: &mut Connection,
        stream: &str,
        publish: &impl Fn(V) -> Result<()>,
    ) -> Result<()> {
        if let Some(run) = &self.running {
            if !run.thread.is_finished() {
                if !run.request.token.is_empty() && !active(db, &run.request.token)? {
                    self.stop.store(true, Ordering::Release);
                    self.turn_cancelled = true;
                }
                return Ok(());
            }
            let run = self.running.take().unwrap();
            let (session, reply) = run
                .thread
                .join()
                .unwrap_or_else(|_| (Session::default(), json!({"error":"Browser action failed"})));
            self.session = session;
            self.finished = Some((run.request, reply));
            // Stale replies to the cancelled command are ignored by id, so the
            // connection stays usable. A Stop from the owner still resets it.
            if std::mem::take(&mut self.turn_cancelled)
                && !self.queue.iter().any(|r| r.args["action"] == "stop")
            {
                self.stop.store(false, Ordering::Release);
            }
        }
        if let Some((request, answer)) = &self.finished {
            let mut result = answer.clone();
            if request.id.is_empty() {
                if request.args["action"] == "screenshot" {
                    save_capture(db, request, &mut result)?;
                }
                publish(json!({"type":"browser","stream":stream,"data":result}))?;
            } else {
                // Retry only the receipt on contention. A click cannot be sent twice.
                let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                if active(&tx, &request.token)? {
                    if request.args["action"] == "screenshot"
                        && let Err(error) = save_capture(&tx, request, &mut result)
                    {
                        result = json!({"error":format!("{error:#}")});
                    }
                    tx.execute(
                        "UPDATE browser_calls SET args=NULL,reply=?1 WHERE id=?2",
                        params![result.to_string(), request.id],
                    )?;
                }
                tx.commit()?;
            }
            self.finished = None;
        }
        if !self.session.turn.is_empty() && !active(db, &self.session.turn)? {
            self.session.release();
        }
        let request = if self
            .queue
            .front()
            .is_some_and(|r| r.args["action"] != "view")
        {
            self.queue.pop_front()
        } else {
            Request::next(db)?.or_else(|| self.queue.pop_front())
        };
        let Some(request) = request else {
            return Ok(());
        };
        let mut session = std::mem::take(&mut self.session);
        if self.stop.load(Ordering::Acquire) {
            session = Session::default();
            self.stop = Arc::default();
        }
        let stop = self.stop.clone();
        let input = Request {
            id: request.id.clone(),
            token: request.token.clone(),
            actor: request.actor.clone(),
            args: request.args.clone(),
        };
        let thread = thread::Builder::new()
            .name("shared-browser".into())
            .spawn(move || {
                let result = session
                    .act(&input, stop)
                    .unwrap_or_else(|error| json!({"error":format!("{error:#}")}));
                (session, result)
            })?;
        self.running = Some(Running { request, thread });
        Ok(())
    }
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "Uses an installed Chromium browser and a temporary room"]
fn a_turn_ending_mid_action_keeps_the_shared_page() -> Result<()> {
    use super::tests::{home, send};
    let (dir, mut room) = home();
    let page = dir.path().join("slow.html");
    // The click handler blocks the page for three seconds.
    fs::write(
        &page,
        r#"<title>Slow</title><button onclick="const t=Date.now();while(Date.now()-t<3000){}">Wait</button>"#,
    )?;
    let url = format!("file:///{}", page.to_string_lossy().replace('\\', "/"));
    for owner in ["codex", "opus"] {
        let id = send(&mut room, json!({"action":"create","owner":owner,"title":owner}))?;
        send(&mut room, json!({"action":"update","task_id":id,"start":true,"direct":true}))?;
    }
    send(&mut room, json!({"action":"resume"}))?;
    let first = scheduler::claim(&mut room.data.db, 0)?.context("First turn")?;
    let second = scheduler::claim(&mut room.data.db, 0)?.context("Second turn")?;
    let path = PathBuf::from(room.data.db.path().unwrap());
    let client = |who: &V, args: V| -> Result<thread::JoinHandle<Result<V>>> {
        let (key, path) = (text(who, "key").to_owned(), path.clone());
        let arguments = crate::protocol::arguments("room_browser", args)?;
        Ok(thread::spawn(move || agent::call(&path, &key, "room_browser", &arguments)))
    };
    let wait = |job: thread::JoinHandle<Result<V>>, room: &mut Room| -> Result<V> {
        while !job.is_finished() || room.workers.browser.pending() {
            room.workers.browser.tick(&mut room.data.db, &room.stream, &|_| Ok(()))?;
            thread::park_timeout(POLL);
        }
        job.join().unwrap()
    };
    let start = wait(client(&first, json!({"action":"open","url":url}))?, &mut room)?;
    let refs = wait(client(&first, json!({"action":"inspect"}))?, &mut room)?["elements"].clone();
    let click = client(&first, json!({"action":"click","ref":refs[0]["ref"]}))?;
    while !room.workers.browser.pending() {
        room.workers.browser.tick(&mut room.data.db, &room.stream, &|_| Ok(()))?;
        thread::park_timeout(POLL);
    }
    room.data.db.execute(
        "UPDATE jobs SET state='failed' WHERE token=?1",
        [text(&first, "key")],
    )?;
    assert!(wait(click, &mut room).is_err());
    let after = wait(client(&second, json!({"action":"inspect"}))?, &mut room)?;
    assert_eq!(after["page"], start["page"], "{after}");
    assert!(text(&after, "title").contains("Slow") || after.to_string().contains("Slow"));
    wait(client(&second, json!({"action":"stop"}))?, &mut room)?;
    Ok(())
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "Uses an installed Chromium browser and a temporary room"]
fn shared_page_survives_control_transfer() -> Result<()> {
    use super::tests::{home, send};
    let (dir, mut room) = home();
    let page = dir.path().join("form.html");
    fs::write(
        &page,
        r#"<title>Sample</title><input><select><option>Red</option><option>Blue</option></select><button onclick="document.querySelector('output').textContent=document.querySelector('input').value+' '+document.querySelector('select').value">Show</button><output></output>"#,
    )?;
    let url = format!("file:///{}", page.to_string_lossy().replace('\\', "/"));
    for owner in ["codex", "opus"] {
        let id = send(
            &mut room,
            json!({"action":"create","owner":owner,"title":owner}),
        )?;
        send(
            &mut room,
            json!({"action":"update","task_id":id,"start":true,"direct":true}),
        )?;
    }
    send(&mut room, json!({"action":"resume"}))?;
    let first = scheduler::claim(&mut room.data.db, 0)?.context("First turn")?;
    let second = scheduler::claim(&mut room.data.db, 0)?.context("Second turn")?;
    let path = PathBuf::from(room.data.db.path().unwrap());
    let mut call = |who: &V, args: V| -> Result<V> {
        let key = text(who, "key").to_owned();
        let path = path.clone();
        let arguments = crate::protocol::arguments("room_browser", args)?;
        let client = thread::spawn(move || agent::call(&path, &key, "room_browser", &arguments));
        while !client.is_finished() {
            room.workers
                .browser
                .tick(&mut room.data.db, &room.stream, &|_| Ok(()))?;
            thread::park_timeout(POLL);
        }
        client.join().unwrap()
    };
    let start = call(&first, json!({"action":"open","url":url}))?;
    assert!(start["running"] == true);
    let observed = call(&first, json!({"action":"inspect"}))?;
    let refs = &observed["elements"];
    assert_eq!(refs[0]["tag"], "INPUT");
    call(
        &first,
        json!({"action":"type","ref":refs[0]["ref"],"text":"sample 7"}),
    )?;
    call(
        &first,
        json!({"action":"select","ref":refs[1]["ref"],"text":"Blue"}),
    )?;
    let blocked = call(&second, json!({"action":"claim"})).unwrap_err();
    assert!(blocked.to_string().contains("controls this browser"));
    call(&first, json!({"action":"release"}))?;
    call(&second, json!({"action":"claim"}))?;
    call(&second, json!({"action":"click","ref":refs[2]["ref"]}))?;
    let result = call(&second, json!({"action":"inspect"}))?;
    assert!(text(&result, "text").contains("sample 7 Blue"), "{result}");
    let shot = call(&second, json!({"action":"screenshot"}))?;
    let saved = agent::call(
        &path,
        text(&first, "key"),
        "room_image",
        &json!({"url":shot["image_url"]}),
    )?;
    assert!(saved["encoded"] == shot["image"]);
    let image = materials::image(&B64.decode(saved["encoded"].as_str().unwrap())?)?;
    assert!(image.width() > 0 && image.height() > 0);
    let extra = call(&second, json!({"action":"new_page"}))?;
    assert_ne!(start["page"], extra["page"]);
    call(
        &second,
        json!({"action":"select_page","page":start["page"]}),
    )?;
    call(&second, json!({"action":"close_page","page":extra["page"]}))?;
    assert!(call(&second, json!({"action":"inspect","page":extra["page"]})).is_err());
    assert!(call(&second, json!({"action":"stop"}))?["running"] == false);
    eprintln!(
        "Observed sample 7 Blue after handoff. Shared screenshot {} x {}. Tabs closed.",
        image.width(),
        image.height()
    );
    Ok(())
}
