//! A room without an open project, and the facts every tile shows.
use super::tests::{control, home, send, temporary_room, with_studio};
use super::*;
use std::cell::RefCell;

/// What the interface receives, the latest of each kind.
fn shown(room: &mut Room) -> Result<V> {
    let seen = RefCell::new(json!({}));
    let link = room.workers.link();
    room.present(
        &|event| {
            seen.borrow_mut()[text(&event, "type")] = event["data"].clone();
            Ok(())
        },
        link,
    )?;
    Ok(seen.into_inner())
}
fn names(room: &Room) -> Result<Vec<String>> {
    let all = room.overview()?;
    let list = all["projects"].as_array().context("No projects")?;
    Ok(list.iter().map(|p| text(p, "name").to_owned()).collect())
}
fn tile(room: &Room, name: &str) -> Result<V> {
    let all = room.overview()?;
    let mut list = all["projects"].as_array().into_iter().flatten();
    list.find(|p| p["name"] == name).cloned().context("No tile")
}
/// The open project's tile says what Home says.
fn agrees_with_home(room: &mut Room) -> Result<V> {
    let home = shown(room)?;
    let name = text(&home["settings"], "project_name").to_owned();
    let tile = tile(room, &name)?;
    let (state, runtime) = (&home["project_state"], &home["runtime_state"]);
    let tasks = state["tasks"].as_array().context("No board")?;
    assert_eq!(tile["total"], tasks.len());
    let done = tasks.iter().filter(|t| t["status"] == "done").count();
    assert_eq!(tile["done"], done);
    assert_eq!(tile["paused"], runtime["paused"]);
    assert_eq!(tile["link"]["connected"], runtime["link"]["connected"]);
    assert_eq!(tile["waiting"], runtime["waiting"]);
    let brief = |list: &V| -> Vec<V> {
        let list = list.as_array().into_iter().flatten();
        list.map(|j| json!([j["agent"], j["state"], j["task_id"], j["title"]]))
            .collect()
    };
    assert_eq!(brief(&tile["runs"]), brief(&runtime["runs"]));
    assert_eq!(brief(&tile["jobs"]), brief(&runtime["jobs"]));
    Ok(tile)
}
/// Leaves `room` with one agent answering. The turn ends when the returned
/// sender delivers its reply.
fn answering(room: &mut Room) -> Result<(V, mpsc::Sender<Result<V>>)> {
    send(
        room,
        json!({"action":"message","channel":"general","update":"@opus inspect the result"}),
    )?;
    send(room, json!({"action":"resume"}))?;
    let mut team = LocalTeam::connect(room, &json!({"standby":true}))?;
    team.remember(room)?;
    let frame = scheduler::claim(&mut room.data.db, 0)?.context("No turn")?;
    let (answer, rx) = mpsc::channel();
    team.active.push(Flight {
        key: text(&frame, "key").to_owned(),
        stop: Default::default(),
        rx,
        tools: mpsc::channel().1,
        received: None,
        pending_events: Default::default(),
        started: std::time::Instant::now(),
        timeout: Duration::MAX,
    });
    room.workers.local = Some(team);
    Ok((frame, answer))
}

#[test]
fn a_new_room_has_no_project_until_one_is_created() -> Result<()> {
    let dir = temporary_room()?;
    let root = dir.path().join("Team");
    let mut room = Room::open(root.clone(), true)?;
    let seen = shown(&mut room)?;
    assert_eq!(seen["project_state"]["project_id"], "");
    assert_eq!(seen["project_state"]["tasks"], json!([]));
    assert_eq!(seen["management"]["projects"], json!([]));
    assert_eq!(seen["runtime_state"]["agents"], json!({}));
    assert!(names(&room)?.is_empty());
    let files: Vec<_> = fs::read_dir(&root)?
        .map(|f| f.map(|f| f.file_name()))
        .collect::<std::io::Result<_>>()?;
    assert!(
        !files
            .iter()
            .any(|f| f.to_string_lossy().contains("project-"))
    );

    let id = room.add_project(&json!({"name":"Garden","open":true}))?;
    assert_eq!(room.id, id);
    assert!(paused(&room.data.db)?);
    let first = agrees_with_home(&mut room)?;
    assert_eq!((&first["done"], &first["total"]), (&json!(0), &json!(0)));
    for taken in ["", "garden"] {
        assert!(room.add_project(&json!({"name":taken})).is_err());
    }
    drop(room);
    assert_eq!(Room::open(root, false)?.id, id);
    Ok(())
}

#[test]
fn closing_and_archiving_survive_a_restart() -> Result<()> {
    let dir = temporary_room()?;
    let root = dir.path().join("Team");
    let mut room = Room::open(root.clone(), true)?;
    let garden = room.add_project(&json!({"name":"Garden","open":true}))?;
    let attic = room.add_project(&json!({"name":"Attic"}))?;
    assert_eq!(room.id, garden);
    control(&mut room, "project_close", json!({}))?;
    assert_eq!(room.id, NONE);
    control(&mut room, "project_close", json!({}))?;

    drop(room);
    let mut room = Room::open(root.clone(), false)?;
    assert_eq!(room.id, NONE);
    control(&mut room, "project_switch", json!({"id":attic}))?;
    assert_eq!(names(&room)?, ["Attic", "Garden"], "The latest comes first");
    assert!(control(&mut room, "project_switch", json!({})).is_err());

    // The open project goes too, down to the last one.
    control(&mut room, "project_archive", json!({"id":attic}))?;
    assert_eq!(room.id, NONE);
    control(&mut room, "project_archive", json!({"id":garden}))?;
    assert!(names(&room)?.is_empty());
    let error = room.add_project(&json!({"name":"Attic"})).unwrap_err();
    assert!(error.to_string().contains("Restore it"));
    drop(room);
    let mut room = Room::open(root, false)?;
    assert_eq!(room.id, NONE);
    assert!(control(&mut room, "project_switch", json!({"id":garden})).is_err());
    assert_eq!(room.id, NONE);
    control(&mut room, "project_archive", json!({"id":garden}))?;
    control(&mut room, "project_switch", json!({"id":garden}))?;
    assert_eq!(names(&room)?, ["Garden"]);
    agrees_with_home(&mut room).map(drop)
}

#[test]
fn an_older_room_keeps_its_studio() -> Result<()> {
    let (dir, mut room) = home();
    let root = dir.path().join("Studio");
    room.catalog.db.execute("DROP TABLE opened_projects", [])?;
    drop(room);
    room = Room::open(root.clone(), false)?;
    assert_eq!(room.id, "home");
    assert_eq!(names(&room)?, ["Studio"]);
    control(&mut room, "project_archive", json!({"id":"home"}))?;
    drop(room);
    let mut room = Room::open(root, false)?;
    assert_eq!(room.id, NONE);
    assert_eq!(
        shown(&mut room)?["management"]["projects"][0]["archived"],
        true
    );
    Ok(())
}

#[test]
fn a_team_goes_on_while_no_project_is_open() -> Result<()> {
    let (dir, mut room) = home();
    let quiet = |_| Ok(());
    let (frame, answer) = answering(&mut room)?;
    assert_eq!(agrees_with_home(&mut room)?["runs"][0]["agent"], "opus");
    let error = control(&mut room, "project_archive", json!({"id":"home"})).unwrap_err();
    assert!(error.to_string().contains("Pause the team"));

    control(&mut room, "project_close", json!({}))?;
    let (_, busy, wait) = room.tick_projects(&quiet)?;
    assert!(busy);
    let there = tile(&room, "Studio")?;
    assert_eq!(there["link"]["connected"], true);
    assert_eq!(there["runs"][0]["agent"], "opus");
    assert!(control(&mut room, "project_archive", json!({"id":"home"})).is_err());

    answer
        .send(Ok(super::tests::reply(&frame, "answer", "")))
        .unwrap();
    thread::sleep(wait);
    assert!(!room.tick_projects(&quiet)?.1);
    assert_eq!(tile(&room, "Studio")?["runs"], json!([]));

    // It comes back with the room, and with the project when that is opened.
    drop(room);
    let mut room = Room::open(dir.path().join("Studio"), false)?;
    room.resume_projects(&quiet)?;
    assert_eq!(room.id, NONE);
    assert_eq!(tile(&room, "Studio")?["link"]["connected"], true);
    control(&mut room, "project_switch", json!({"id":"home"}))?;
    assert!(room.workers.local.is_some());
    let sent: i64 = room
        .data
        .db
        .query_row("SELECT count(*) FROM receipts", [], |r| r.get(0))?;
    assert_eq!(sent, 1);
    // An archived project has no team at work out of sight.
    control(&mut room, "project_close", json!({}))?;
    control(&mut room, "project_archive", json!({"id":"home"}))?;
    assert!(room.background.is_empty());
    drop(room);
    let mut room = Room::open(dir.path().join("Studio"), false)?;
    room.resume_projects(&quiet)?;
    assert!(room.background.is_empty());
    Ok(())
}

#[test]
fn a_team_archived_at_work_by_an_older_version_rests() -> Result<()> {
    let (dir, mut room) = home();
    let root = dir.path().join("Studio");
    let quiet = |_| Ok(());
    let _turn = answering(&mut room)?;
    control(&mut room, "project_close", json!({}))?;
    // Version 1.1.1 only marked the project and let its team go on.
    room.catalog
        .db
        .execute("UPDATE projects SET archived=1 WHERE id='home'", [])?;
    drop(room);
    let mut room = Room::open(root.clone(), false)?;
    room.resume_projects(&quiet)?;
    assert!(room.background.is_empty());

    // Taken back, it does not start by itself either.
    control(&mut room, "project_archive", json!({"id":"home"}))?;
    drop(room);
    let mut room = Room::open(root, false)?;
    room.resume_projects(&quiet)?;
    assert_eq!(names(&room)?, ["Studio"]);
    assert!(room.background.is_empty());
    Ok(())
}

#[test]
fn a_tile_counts_and_waits_like_home() -> Result<()> {
    let (_dir, mut room) = home();
    let mut cards = Vec::new();
    for (title, priority) in [
        ("Open", 3),
        ("Finished", 3),
        ("Waits", 3),
        ("Waits more urgently", 1),
        ("Put away", 3),
        ("Thrown away", 3),
        ("Stuck", 3),
    ] {
        cards.push(send(
            &mut room,
            json!({"action":"create","owner":"codex","title":title,"priority":priority}),
        )?);
    }
    let db = &room.data.db;
    let set = |card: &str, status: &str| {
        db.execute("UPDATE work SET status=?2 WHERE id=?1", [card, status])
    };
    set(&cards[1], "done")?;
    set(&cards[2], "review")?;
    set(&cards[3], "review")?;
    set(&cards[4], "review")?;
    db.execute("INSERT INTO archived_cards(task) VALUES(?1)", [&cards[4]])?;
    db.execute(
        "INSERT INTO jobs VALUES('j',?1,'work','codex','interrupted','',0,'{}')",
        [&cards[6]],
    )?;
    control(&mut room, "delete_card", json!({"task_id":cards[5]}))?;
    send(
        &mut room,
        json!({"action":"message","channel":"general","update":"@opus a question is no card"}),
    )?;
    let open = agrees_with_home(&mut room)?;
    assert_eq!((&open["done"], &open["total"]), (&json!(1), &json!(5)));
    let waiting = open["waiting"].as_array().context("No list")?;
    let waiting: Vec<_> = waiting.iter().map(|w| text(w, "id")).collect();
    assert_eq!(waiting, [&cards[3], &cards[2]]);

    // A closed project says the same, read from its file and left untouched.
    control(&mut room, "project_close", json!({}))?;
    assert!(room.background.is_empty());
    let away = tile(&room, "Studio")?;
    for fact in ["done", "total", "waiting", "jobs", "paused", "members"] {
        assert_eq!(away[fact], open[fact], "{fact}");
    }
    assert!(away["link"].is_null());
    Ok(())
}

#[test]
fn a_tile_shows_what_an_older_or_damaged_project_still_tells() -> Result<()> {
    let dir = temporary_room()?;
    let root = dir.path().join("Studio");
    let mut room = with_studio(root.clone())?;
    let title = json!({"action":"create","title":"Earlier work"});
    send(&mut room, title)?;
    room.add_project(&json!({"name":"Damaged"}))?;
    control(&mut room, "project_close", json!({}))?;
    let path = root.join("project-home.zcwork");
    let tables = |db: &Connection| -> rusqlite::Result<i64> {
        db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))
    };
    let old = Connection::open(&path)?;
    old.execute_batch(
        "PRAGMA foreign_keys=OFF; DROP TABLE chat_dispatch; DROP TABLE archived_cards; DROP TABLE deleted_cards;",
    )?;
    let before = tables(&old)?;
    drop(old);
    let broken: String =
        room.catalog
            .db
            .query_row("SELECT id FROM projects WHERE name='Damaged'", [], |r| {
                r.get(0)
            })?;
    fs::write(root.join(format!("project-{broken}.zcwork")), "no database")?;

    assert_eq!(tile(&room, "Studio")?["total"], 1);
    assert!(tile(&room, "Damaged")?["error"].is_string());
    assert_eq!(tables(&Connection::open(path)?)?, before);
    Ok(())
}

#[test]
fn only_the_projects_can_be_arranged_while_none_is_open() -> Result<()> {
    let dir = temporary_room()?;
    let root = dir.path().join("Team");
    let (ask, rx) = mpsc::channel();
    let (tell, events) = mpsc::channel();
    let worker = thread::spawn(move || {
        run(root, true, rx, &|event| {
            tell.send(event).context("Test ended")
        })
    });
    let wait = |kind: &str| -> Result<V> {
        loop {
            let event = events.recv_timeout(Duration::from_secs(60))?;
            if event["type"] == kind {
                return Ok(event);
            }
        }
    };
    let state = wait("project_state")?["data"].clone();
    let with = |mut command: V| {
        command["room"] = state["project_id"].clone();
        command["stream"] = state["stream_id"].clone();
        command["rev"] = state["rev"].clone();
        command
    };
    for command in [
        json!({"action":"create","title":"Nowhere"}),
        json!({"action":"message","channel":"general","update":"Hello"}),
        json!({"action":"pause"}),
        json!({"action":"control","op":"run","body":{}}),
        json!({"action":"control","op":"repository","body":{"path":""}}),
        json!({"action":"files","op":"review"}),
        json!({"action":"trail","task_id":""}),
        json!({"action":"resource","op":"backup","body":{}}),
        json!({"action":"browser","body":{"action":"open"}}),
        json!({"action":"project_check"}),
    ] {
        ask.send(with(command))?;
        assert_eq!(wait("refused")?["text"], "Open or create a project first");
    }
    // What was still asked of a project that is closed by now is no mistake.
    ask.send(json!({"action":"trail","stream":"earlier","task_id":"t"}))?;
    ask.send(json!({"action":"browser","stream":"earlier","room":"earlier","body":{}}))?;
    ask.send(json!({"action":"overview"}))?;
    let answer = loop {
        let event = events.recv_timeout(Duration::from_secs(60))?;
        assert_ne!(event["type"], "refused");
        if event["type"] == "overview" {
            break event;
        }
    };
    assert_eq!(answer["data"]["projects"], json!([]));
    ask.send(with(
        json!({"action":"control","op":"project_add","body":{"name":"First","open":true}}),
    ))?;
    assert_eq!(wait("control_saved")?["op"], "project_add");
    assert_eq!(wait("settings")?["data"]["project_name"], "First");
    drop(ask);
    worker.join().unwrap()
}
