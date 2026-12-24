//! Team presets: what they keep, what a project gets, and what stays apart.
use super::*;

const LOOKS: [(&str, [u8; 2]); 3] = [
    ("opus", [2, 5]),
    ("claude-voice", [0, 7]),
    ("local", [1, 3]),
];
fn looks() -> V {
    LOOKS
        .iter()
        .map(|(who, look)| ((*who).to_owned(), json!(look)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}
/// A team in which every setting differs from what a new teammate has.
fn claude_team(room: &mut Room) -> Result<()> {
    for who in ["codex", "gemini"] {
        send(
            room,
            json!({"action":"control","op":members::LEFT,"agent":who,"body":{"lead":"opus","backup":""}}),
        )?;
    }
    for (op, body) in [
        (
            "edit_member",
            json!({"name":"opus","engine":"opus","model":"claude-opus-5-6","effort":"max","text":"Plans and merges","env_account":true}),
        ),
        (
            "add_member",
            json!({"name":"claude-voice","engine":"opus","effort":"high","text":"Builds the room"}),
        ),
        (
            "add_member",
            json!({"name":"local","engine":"local","model":"qwen","port":1234,"text":""}),
        ),
        ("lead", json!({"lead":"opus","backup":"claude-voice"})),
    ] {
        control(room, op, body)?;
    }
    let mut c = config(&room.data.db)?;
    c["agents"]["opus"]["skills"] = json!([{"name":"approved-here"}]);
    c["agents"]["local"]["paused"] = json!(true);
    save(&room.data.db, &c)
}
fn keep(room: &mut Room, name: &str) -> Result<V> {
    control(room, "preset_save", json!({"name":name,"looks":looks()}))?;
    Ok(preset(room, name))
}
fn preset(room: &Room, name: &str) -> V {
    let all = room.presets().unwrap();
    all.into_iter().find(|p| p["name"] == name).unwrap()
}
fn create(room: &mut Room, name: &str, preset: &V) -> Result<String> {
    control(
        room,
        "project_add",
        json!({"name":name,"preset":preset["id"]}),
    )
}
fn open(room: &mut Room, name: &str) -> Result<()> {
    let id: String =
        room.catalog
            .db
            .query_row("SELECT id FROM projects WHERE name=?1", [name], |r| {
                r.get(0)
            })?;
    control(room, "project_switch", json!({"id":id})).map(drop)
}
/// Takes a preset over, with those who leave as the window has shown them.
fn take(room: &mut Room, preset: &V) -> Result<String> {
    let leaves = presets::leavers(&config(&room.data.db)?["agents"], preset);
    control(
        room,
        presets::USE,
        json!({"id":preset["id"],"leaves":leaves}),
    )
}
fn setups(c: &V) -> V {
    let team = c["agents"].as_object().unwrap().iter();
    team.map(|(who, m)| (who.clone(), presets::setup(m)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}
fn refused(outcome: Result<String>, says: &str) {
    let error = format!("{:#}", outcome.unwrap_err());
    assert!(error.contains(says), "{error}");
}

#[test]
fn presets_are_tidied_and_used_while_no_project_is_open() -> Result<()> {
    let (_dir, mut room) = home();
    claude_team(&mut room)?;
    let kept = keep(&mut room, "Claude team")?;
    let spare = keep(&mut room, "Spare")?;
    control(&mut room, "project_close", json!({}))?;
    for (op, body) in [
        ("preset_rename", json!({"id":kept["id"],"name":"Builders"})),
        ("preset_delete", json!({"id":spare["id"]})),
    ] {
        room.admit(&json!({"action":"control","op":op}))?;
        control(&mut room, op, body)?;
    }
    // There is no team to keep or to change.
    for op in ["preset_save", "preset_change", presets::USE] {
        assert!(room.admit(&json!({"action":"control","op":op})).is_err());
    }
    control(
        &mut room,
        "project_add",
        json!({"name":"Garden","preset":kept["id"],"open":true}),
    )?;
    let c = config(&room.data.db)?;
    assert_eq!(setups(&c), setups(&kept));
    // Its tile shows the team as this project has it.
    let all = room.overview()?;
    let mut tiles = all["projects"].as_array().unwrap().iter();
    let garden = tiles.find(|tile| tile["name"] == "Garden").unwrap();
    assert_eq!(garden["looks"], looks());
    assert_eq!(garden["members"], 3);
    Ok(())
}

#[test]
fn a_new_project_gets_the_whole_team_of_a_preset() -> Result<()> {
    let (dir, mut room) = home();
    claude_team(&mut room)?;
    let before = config(&room.data.db)?;
    let kept = keep(&mut room, "Claude team")?;
    create(&mut room, "Second study", &kept)?;
    // The preset and the project outlast the window.
    drop(room);
    let mut room = Room::open(dir.path().join("Studio"), false)?;
    assert_eq!(preset(&room, "Claude team"), kept);
    open(&mut room, "Second study")?;
    let c = config(&room.data.db)?;
    assert_eq!(setups(&c), setups(&before));
    assert_eq!(
        c["agents"]["opus"],
        json!({"engine":"opus","model":"claude-opus-5-6","effort":"max","role":"Plans and merges","port":null,"paused":false})
    );
    assert_eq!(c["agents"]["local"]["paused"], true);
    assert_eq!(
        json!([c["lead"], c["backup"]]),
        json!(["opus", "claude-voice"])
    );
    assert_eq!(c["looks"], looks());
    // The window can show it, and the lead can be asked.
    let seen = std::cell::RefCell::new(V::Null);
    room.present(
        &|event| {
            let mut seen = seen.borrow_mut();
            for (key, value) in event["data"].as_object().into_iter().flatten() {
                seen[key] = value.clone();
            }
            Ok(())
        },
        json!({}),
    )?;
    let seen = seen.into_inner();
    assert_eq!(seen["presets"], json!([kept]));
    assert_eq!(seen["looks"], looks());
    send(
        &mut room,
        json!({"action":"message","channel":"general","update":"@manager hello"}),
    )?;
    Ok(())
}

#[test]
fn presets_and_projects_never_change_each_other() -> Result<()> {
    let (_dir, mut room) = home();
    claude_team(&mut room)?;
    let kept = keep(&mut room, "Claude team")?;
    create(&mut room, "Second study", &kept)?;
    let read = |room: &Room| -> Result<V> {
        let id: String = room.catalog.db.query_row(
            "SELECT id FROM projects WHERE name='Second study'",
            [],
            |r| r.get(0),
        )?;
        config(&Connection::open(
            room.root.join(format!("project-{id}.zcwork")),
        )?)
    };
    let made = read(&room)?;

    // The team here changes, and the preset only when it is saved over.
    control(
        &mut room,
        "edit_member",
        json!({"name":"opus","engine":"opus","effort":"low","text":"Rests"}),
    )?;
    send(
        &mut room,
        json!({"action":"control","op":"look","agent":"opus","body":{"look":[0,0]}}),
    )?;
    assert_eq!(preset(&room, "Claude team"), kept);
    control(
        &mut room,
        "preset_change",
        json!({"id":kept["id"],"looks":{}}),
    )?;
    let changed = preset(&room, "Claude team");
    assert_eq!(changed["agents"]["opus"]["effort"], "low");
    assert_eq!(changed["looks"]["opus"], json!([0, 0]));
    assert_eq!(read(&room)?, made);
    control(&mut room, "preset_delete", json!({"id":kept["id"]}))?;
    assert!(room.presets()?.is_empty());
    assert_eq!(read(&room)?, made);
    refused(create(&mut room, "Third study", &kept), "no longer exists");
    refused(take(&mut room, &kept), "no longer exists");
    let made: i64 = room
        .catalog
        .db
        .query_row("SELECT count(*) FROM projects", [], |r| r.get(0))?;
    assert_eq!(made, 2);
    Ok(())
}

#[test]
fn names_differ_by_more_than_their_capitals() -> Result<()> {
    let (_dir, mut room) = home();
    let first = keep(&mut room, "Über team")?;
    for name in ["über TEAM", "  Über team "] {
        refused(
            control(&mut room, "preset_save", json!({"name":name})),
            "called Über team",
        );
    }
    refused(
        control(&mut room, "preset_save", json!({"name":"  "})),
        "a name",
    );
    let second = keep(&mut room, "Reviewers")?;
    let rename = |id: &V, name: &str| json!({"id":id,"name":name});
    refused(
        control(
            &mut room,
            "preset_rename",
            rename(&second["id"], "ÜBER team"),
        ),
        "called Über team",
    );
    // Its own name may change its capitals.
    control(
        &mut room,
        "preset_rename",
        rename(&first["id"], "über Team"),
    )?;
    assert_eq!(preset(&room, "über Team")["agents"], first["agents"]);
    refused(
        control(&mut room, "preset_rename", rename(&json!("gone"), "Other")),
        "no longer exists",
    );
    Ok(())
}

#[test]
fn a_running_project_takes_a_preset_over_in_one_step() -> Result<()> {
    let (_dir, mut room) = home();
    claude_team(&mut room)?;
    let kept = keep(&mut room, "Claude team")?;
    control(&mut room, "project_add", json!({"name":"Mixed"}))?;
    open(&mut room, "Mixed")?;
    // Without anyone on the team it is simply filled.
    take(&mut room, &kept)?;
    assert_eq!(setups(&config(&room.data.db)?), setups(&kept));

    seat_everyone(&room)?;
    let mut c = config(&room.data.db)?;
    c["agents"].as_object_mut().unwrap().remove("claude-voice");
    c["agents"]["opus"]["skills"] = json!([{"name":"approved-here"}]);
    c["agents"]["opus"]["env_account"] = json!(true);
    c["agents"]["local"] = json!({"engine":"codex","paused":false,"role":"","env_account":true});
    c["audit"]["enabled"] = json!(true);
    save(&room.data.db, &c)?;
    let left = ready(&mut room, "gemini");
    let goes_on = ready(&mut room, "opus");
    send(
        &mut room,
        json!({"action":"control","op":"stop","agent":"opus","body":{}}),
    )?;
    take(&mut room, &kept)?;
    let c = config(&room.data.db)?;
    assert_eq!(setups(&c), setups(&kept));
    assert_eq!(
        json!([c["lead"], c["backup"], c["looks"]]),
        json!(["opus", "claude-voice", looks()])
    );
    // What a preset leaves out stays with whoever was here before.
    let opus = &c["agents"]["opus"];
    assert_eq!(opus["skills"][0]["name"], "approved-here");
    assert_eq!(
        json!([opus["env_account"], opus["paused"]]),
        json!([true, true])
    );
    // An account belongs to the provider it was chosen for.
    assert_eq!(c["agents"]["local"]["env_account"], false);
    // The backup is at work, so check-ins go on.
    assert_eq!(c["audit"]["enabled"], true);
    let owner = |id: &str| -> Result<String> {
        Ok(room
            .data
            .db
            .query_row("SELECT owner FROM work WHERE id=?1", [id], |r| r.get(0))?)
    };
    assert_eq!(
        (owner(&left)?, owner(&goes_on)?),
        (String::new(), "opus".into())
    );
    // Work that was assigned before keeps the model it was assigned with.
    let route: String = room.data.db.query_row(
        "SELECT json_extract(info,'$.routes.opus') FROM jobs WHERE task=?1",
        [&goes_on],
        |r| r.get(0),
    )?;
    assert!(!route.contains("claude-opus-5-6"), "{route}");
    let told: String = room.data.db.query_row(
        "SELECT body FROM history WHERE kind=?1 ORDER BY id DESC LIMIT 1",
        [presets::USE],
        |r| r.get(0),
    )?;
    assert_eq!(
        told,
        "The team is now Claude team. Added @claude-voice. Changed @local, @opus."
    );
    Ok(())
}

/// A team that rests two of its members, for example because their provider is
/// out of usage, rests them in the next project as well.
#[test]
fn whoever_is_stopped_joins_stopped() -> Result<()> {
    let (_dir, mut room) = home();
    let stop = |room: &mut Room, who: &str| {
        send(
            room,
            json!({"action":"control","op":"stop","agent":who,"body":{}}),
        )
    };
    let paused = |room: &Room| -> Result<V> {
        let team = &config(&room.data.db)?["agents"];
        Ok(json!(
            ["codex", "gemini", "opus"].map(|who| &team[who]["paused"])
        ))
    };
    stop(&mut room, "codex")?;
    stop(&mut room, "gemini")?;
    let kept = keep(&mut room, "Claude team")?;
    create(&mut room, "Second study", &kept)?;
    open(&mut room, "Second study")?;
    assert_eq!(paused(&room)?, json!([true, true, false]));

    // Whoever is on the team already stays as they are.
    control(&mut room, "project_add", json!({"name":"Mixed"}))?;
    open(&mut room, "Mixed")?;
    for who in ["codex", "opus"] {
        control(&mut room, "add_member", json!({"name":who,"engine":who}))?;
    }
    stop(&mut room, "opus")?;
    take(&mut room, &kept)?;
    assert_eq!(paused(&room)?, json!([false, true, true]));
    Ok(())
}

#[test]
fn nothing_changes_when_someone_cannot_leave() -> Result<()> {
    let (_dir, mut room) = home();
    let kept = {
        let team = json!({"agents":{"opus":{"engine":"opus","effort":"max"},"neu":{"engine":"opus"}},"lead":"neu","backup":"opus","looks":looks()});
        room.catalog.db.execute(
            "INSERT INTO team_presets VALUES('p','Two',?1)",
            [team.to_string()],
        )?;
        preset(&room, "Two")
    };
    let waiting = ready(&mut room, "codex");
    ready(&mut room, "gemini");
    send(&mut room, json!({"action":"resume"}))?;
    room.data
        .db
        .execute("UPDATE jobs SET due=due+60 WHERE task=?1", [&waiting])?;
    call(&mut room, 0, "gemini");
    let state = |room: &Room| -> Result<String> {
        Ok(room.data.db.query_row(
            "SELECT (SELECT value FROM options)||(SELECT json_group_array(json_array(id,owner,status)) FROM work)
             ||(SELECT json_group_array(json_array(task,actor,state,info)) FROM jobs)||(SELECT count(*) FROM history)", [], |r| r.get(0))?)
    };
    let before = state(&room)?;
    // Codex could go, but gemini is working. So nobody goes.
    refused(take(&mut room, &kept), "@gemini is working. Stop it first.");
    assert_eq!(state(&room)?, before);
    // The owner has to have seen everyone who leaves.
    let unseen = json!({"id":"p","leaves":["codex"]});
    refused(control(&mut room, presets::USE, unseen), "has changed");
    assert_eq!(state(&room)?, before);
    send(
        &mut room,
        json!({"action":"control","op":"stop","agent":"gemini","body":{}}),
    )?;
    take(&mut room, &kept)?;
    assert_eq!(config(&room.data.db)?["lead"], "neu");
    let named: i64 = room.data.db.query_row(
        "SELECT (SELECT count(*) FROM jobs WHERE actor IN ('codex','gemini'))+(SELECT count(*) FROM work WHERE owner IN ('codex','gemini'))",
        [], |r| r.get(0))?;
    assert_eq!(named, 0);
    Ok(())
}

#[test]
fn a_goal_passes_to_someone_who_stays() -> Result<()> {
    let (dir, mut room) = home();
    claude_team(&mut room)?;
    let kept = keep(&mut room, "Claude team")?;
    seat_everyone(&room)?;
    let mut c = config(&room.data.db)?;
    c["agents"]
        .as_object_mut()
        .unwrap()
        .retain(|who, _| who != "opus" && who != "claude-voice");
    c["agents"]["local"] = profile("codex");
    c["backup"] = json!("gemini");
    save(&room.data.db, &c)?;
    let folder = dir.path().join("Main");
    let path = folder.to_str().unwrap();
    linked_tree(path)?;
    let goal = start_project(&mut room, path, "Compare the implementations", 0)?;
    take(&mut room, &kept)?;
    assert_eq!(config(&room.data.db)?["goal"]["owner"], "opus");
    // Codex's place never went to gemini, who left with it.
    let notes: String = room.data.db.query_row(
        "SELECT group_concat(body) FROM history WHERE task=?1 AND kind=?2",
        [&goal, members::LEFT],
        |r| r.get(0),
    )?;
    assert!(
        notes.contains("@opus leads this goal now.") && !notes.contains("@gemini"),
        "{notes}"
    );
    Ok(())
}

#[test]
fn a_catalogue_from_an_earlier_version_opens() -> Result<()> {
    let (dir, room) = home();
    room.catalog.db.execute_batch("DROP TABLE team_presets")?;
    room.data
        .db
        .execute("UPDATE options SET value=json_remove(value,'$.looks')", [])?;
    drop(room);
    let mut room = Room::open(dir.path().join("Studio"), false)?;
    assert!(room.presets()?.is_empty());
    let kept = keep(&mut room, "First")?;
    // An empty team cannot be kept, and a look is two small numbers.
    control(&mut room, "project_add", json!({"name":"Empty"}))?;
    for look in [json!([1]), json!([1, 256]), json!("red")] {
        refused(
            control(
                &mut room,
                "preset_change",
                json!({"id":kept["id"],"looks":{"opus":look}}),
            ),
            "robot and a finish",
        );
    }
    open(&mut room, "Empty")?;
    refused(
        control(&mut room, "preset_save", json!({"name":"Nobody"})),
        "Nobody is on the team",
    );
    take(&mut room, &kept)?;
    assert_eq!(config(&room.data.db)?["lead"], "codex");
    Ok(())
}
