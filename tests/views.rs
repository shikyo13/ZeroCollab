#![cfg(feature = "preview")]
use eframe::egui_wgpu;
use egui_kittest::{
    Harness,
    kittest::Queryable,
    wgpu::{WgpuTestRenderer, create_render_state, default_wgpu_setup},
};
use serde_json::json;
use zerocollab::{
    session::Source,
    studio::{Appearance, Studio, Style},
};

/// Task, agent, kind and text of the sample events, newest first.
const HISTORY: [(usize, &str, &str, &str); 11] = [
    (
        3,
        "gemini",
        "progress",
        "The second blind trial is running. Both arms have the same budget.",
    ),
    (
        5,
        "codex",
        "handoff",
        "@opus The cold trace is ready. A second pass reads the same records.",
    ),
    (
        7,
        "codex",
        "submit",
        "Forty paired runs agree. The compact layout reads 31% fewer records.",
    ),
    (
        4,
        "opus",
        "review",
        "Titles stay readable at 640 points. One label is cut off in the list.",
    ),
    (
        6,
        "gemini",
        "blocker",
        "Two sources have no licence on file.",
    ),
    (
        5,
        "codex",
        "finding",
        "Most of the start-up time is one file read twice.",
    ),
    (
        8,
        "opus",
        "submit",
        "The narrow layout keeps the poster's three sizes of type.",
    ),
    (9, "user", "approve", "approve"),
    (
        9,
        "gemini",
        "submit",
        "The control sample matches its checksum.",
    ),
    (10, "codex", "progress", "Raw logs are copied and hashed."),
    (0, "user", "create", "create"),
];

/// Seconds since 1970, as the room keeps time.
fn since_epoch() -> f64 {
    let now = std::time::SystemTime::now();
    let past = now.duration_since(std::time::UNIX_EPOCH);
    past.unwrap().as_secs_f64()
}
fn example() -> Studio {
    let now = since_epoch();
    let mut ui = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    ui.preview = true;
    // Windows may have its animations off, as on the machine that runs the checks.
    ui.set_motion(true);
    let rows = [
        (
            "open",
            "Sketch the alternate concept",
            "opus",
            "Two editorial directions",
            2,
        ),
        (
            "open",
            "Isolate the window resize cost",
            "codex",
            "Profile a cold start",
            3,
        ),
        (
            "open",
            "Write the study brief",
            "",
            "Define exclusions first",
            3,
        ),
        (
            "working",
            "Measure transfer to a new task",
            "gemini",
            "Run the second blind trial",
            1,
        ),
        (
            "working",
            "Review the native board",
            "opus",
            "Reproduce on small screens",
            2,
        ),
        (
            "working",
            "Inspect read amplification",
            "codex",
            "Capture a cold trace",
            3,
        ),
        (
            "blocked",
            "Confirm the test corpus",
            "gemini",
            "Waiting on source rights",
            1,
        ),
        (
            "review",
            "Compare memory layouts",
            "codex",
            "Read the evidence",
            2,
        ),
        (
            "review",
            "Revise the poster typography and adapt its layout for a mobile viewport",
            "opus",
            "Open the latest preview",
            3,
        ),
        (
            "done",
            "Verify the control sample",
            "gemini",
            "Reviewed by the team",
            2,
        ),
        (
            "done",
            "Preserve the raw logs",
            "codex",
            "Checksums recorded",
            3,
        ),
    ];
    let tasks:Vec<_>=rows.iter().enumerate().map(|(i,(status,title,owner,next,priority))|json!({
        "id":format!("{:08x}",i+22),"status":status,"title":title,"owner":owner,"next_action":next,
        "job":if *status=="working"{json!({"id":format!("run-{i}"),"state":"running","sealed":*owner=="opus","tool":if *owner=="codex"{"lw lines"}else{"Read manifest"},"draft":if *owner=="codex"{"A second pass reads the same records."}else{"Comparing the trial and control."}})}else{serde_json::Value::Null},
        "priority":priority,"details":"Preserve the same inputs and compare each run with its paired control.",
        "paths":["study/measure.rs"],"updated":now-240.*(i as f64+1.),
        "reviewer":if *status=="review"{json!("user")}else{serde_json::Value::Null},
        "submitted":if *status=="review"{json!("5f1c")}else{serde_json::Value::Null},
        "evidence":if *status=="review"{json!("Forty paired runs agree. The compact layout reads 31% fewer records.")}else{serde_json::Value::Null},
        "updates":HISTORY.iter().enumerate().filter(|(_,e)|e.0==i).map(|(n,(_,by,kind,text))|json!({"id":HISTORY.len()-n,"by":by,"kind":kind,"text":text,"time":now-300.*(n as f64+0.4)})).collect::<Vec<_>>()
    })).collect();
    ui.apply_preview(json!({"type":"project_state","data":{"stream_id":"preview","project_id":"lab","rev":76,"tasks":tasks}}));
    ui.settings = json!({"project_id":"lab","project_name":"Studio trials","repository":"D:/Dev/Projects/Studio","sessions":[{"id":"team","title":"General"}]});
    ui.runtime = json!({"agents":{"codex":{"state":"working"},"gemini":{"state":"working"},"opus":{"state":"working"}},
        "runs":[{"id":"rs","agent":"codex","task_id":"0000001b"},{"id":"ov","agent":"opus","task_id":"0000001a"},{"id":"gm","agent":"gemini","task_id":"00000019"}],"waiting":[{"id":"0000001d","kind":"review","by":"codex","at":now-1920.},{"id":"0000001e","kind":"review","by":"opus","at":now-2160.}],"answered":[]});
    ui.runtime["link"] = json!({"connected":true});
    ui.runtime["jobs"] = json!(
        ui.board.lanes[1]
            .iter()
            .map(|c| {
                let mut j = c.data["job"].clone();
                j["task_id"] = c.data["id"].clone();
                j["agent"] = c.data["owner"].clone();
                j["phase"] = json!("project");
                j["title"] = c.data["title"].clone();
                j["reason"] = if j["sealed"] == true {
                    json!("Sealed")
                } else {
                    j["tool"].clone()
                };
                j
            })
            .collect::<Vec<_>>()
    );
    for (run, agent, title, body) in [
        (
            "ov",
            "opus",
            "Inspect the layout",
            "This sealed placeholder must never appear.",
        ),
        (
            "rs",
            "codex",
            "Read the timing log",
            "I found a second pass over the same records. I’m checking how much time each pass takes before changing the index.",
        ),
        (
            "gm",
            "gemini",
            "Read the study manifest",
            "The test and control have the same experience budget. I’ll check whether the difference survives a change of task family. Both reports will retain the raw observations.",
        ),
    ] {
        ui.live.say(&json!({"run":run,"message":"a","agent":agent,"text":body,"end":body.chars().count(),"draft":true,"sealed":agent=="opus"}),true);
        ui.live
            .notice(json!({"agent":agent,"label":title,"status":"running","time":now-20.}));
    }
    for (agent, run, length, steps) in [
        (
            "codex",
            "rs",
            412.,
            &[
                "Read",
                "Read",
                "Grep",
                "Read",
                "Edit",
                "cargo test",
                "Read",
                "Edit",
                "Bash",
                "cargo test",
                "Read",
            ][..],
        ),
        (
            "gemini",
            "gm",
            95.,
            &["Read", "Glob", "Read", "WebSearch"][..],
        ),
        ("opus", "ov", 1310., &[][..]),
    ] {
        let run = ui.runtime["runs"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r["id"] == run)
            .unwrap();
        run["started"] = json!(now - length);
        run["steps"] = json!(steps.len());
        run["step_at"] = json!(now - length * 0.05);
        for (n, label) in steps.iter().enumerate() {
            let at = now - length * (1. - 0.95 * (n as f64 + 0.6) / steps.len() as f64);
            ui.live
                .notice(json!({"agent":agent,"label":label,"status":"finished","time":at}));
        }
    }
    for (n, id, name, activity, k) in [
        (0, "codex", "Codex", "Reading timing log", 5),
        (1, "gemini", "Gemini", "Inspecting the study manifest", 3),
        (2, "opus", "Opus", "working on a team decision", 4),
    ] {
        let title = ui.board.all[&format!("{:08x}", k + 22)].data["title"].clone();
        ui.live.person(json!({"id":id,"name":name,"order":n,"state":"working","activity":activity,"task_title":title}));
    }
    ui.live.link(json!({"id":"1","from":"codex","to":"gemini","kind":"handoff","task_title":"Measure transfer to a new task","text":"Controls are ready for the blind trial."}));
    ui.live.link(json!({"id":"2","from":"gemini","to":"opus","kind":"review_request","task_title":"Review the native board","text":"Check whether task titles remain legible on a narrow screen."}));
    ui
}

/// Draws pictures with the app's own renderer settings. The harness reads
/// textures in software by default, which ignores repeating ones such as the
/// comic's halftone and the console's brushed grain.
fn as_app() -> WgpuTestRenderer {
    let state = create_render_state(default_wgpu_setup());
    *state.renderer.write() = egui_wgpu::Renderer::new(
        &state.device,
        state.target_format,
        egui_wgpu::RendererOptions::default(),
    );
    WgpuTestRenderer::from_render_state(state)
}

#[path = "views/board.rs"]
mod board;
#[path = "views/confirm.rs"]
mod confirm;
#[path = "views/review.rs"]
mod review;
#[path = "views/settings.rs"]
mod settings;
#[path = "views/task.rs"]
mod task;
#[path = "views/team.rs"]
mod team;
#[test]
fn real_views() {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let build = Harness::builder().with_size(eframe::egui::vec2(1370., 810.));
    let build = if save.is_some() {
        build.renderer(as_app())
    } else {
        build
    };
    let mut h = build.build_state(|ctx, app: &mut Studio| app.draw(ctx), example());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(25);
    while !h.state().art_ready() {
        h.step();
        assert!(
            std::time::Instant::now() < deadline,
            "Animation atlas did not load"
        );
        std::thread::park_timeout(std::time::Duration::from_millis(3));
    }
    h.run_steps(4);
    let capture = |h: &mut Harness<'_, Studio>, name: &str| {
        if let Some(dir) = &save {
            h.render()
                .unwrap()
                .save(dir.join(format!("native-{name}.png")))
                .unwrap();
        }
    };
    h.get_by_label("List");
    h.get_by_label("Start goal");
    h.get_by_label("Isolate the window resize cost");
    capture(&mut h, "board");
    if save.is_some() {
        let image = h.render().unwrap();
        let ctx = h.ctx.clone();
        h.state_mut().preview_image(
            &ctx,
            image.as_raw(),
            [image.width() as usize, image.height() as usize],
        );
    }
    h.get_by_label("Live").click();
    h.run_steps(4);
    h.get_by_label("Tool activity");
    assert!(
        h.query_by_label("This sealed placeholder must never appear.")
            .is_none()
    );
    capture(&mut h, "live");
    h.get_by_label("Transcript").click();
    h.run_steps(4);
    h.get_by_label("Sealed position");
    h.get_by_label("Stage").click();
    h.run_steps(4);
    h.get_by_label("Board").click();
    h.run_steps(4);
    h.get_by_label("List").click();
    h.run_steps(4);
    h.get_by_label("Columns");
    capture(&mut h, "list");
    h.get_by_label("Columns").click();
    h.run_steps(4);
    h.set_size(eframe::egui::vec2(640., 540.));
    h.run_steps(4);
    capture(&mut h, "narrow");
    h.set_size(eframe::egui::vec2(1390., 842.));
    for (n, who, job) in [
        (3, "luna", "Comparing the validation results"),
        (4, "curator", "Preparing the visual assets"),
        (5, "atlas", "Checking boundaries"),
    ] {
        h.state_mut().runtime["agents"][who] = json!({"state":"available"});
        h.state_mut().live.person(
            json!({"id":who,"name":who,"order":n,"state":"ready","activity":job,"task_title":job}),
        );
    }
    h.run_steps(3);
    for name in ["Team", "Customize curator", "Sol for curator", "Cobalt for curator"] {
        h.get_by_label(name).click();
        h.run_steps(4);
    }
    h.get_by_label("Cobalt for curator, chosen");
    h.get_by_label("Customize atlas");
    capture(&mut h, "crew");
    h.get_by_label("Live").click();
    h.run_steps(4);
    capture(&mut h, "roster");
    h.get_by_label("Chat").click();
    h.run_steps(4);
    capture(&mut h, "chat");
}

#[test]
fn installed_run() {
    use eframe::egui::vec2;
    use zerocollab::workspace::Workspace;
    let Some(source) = std::env::var_os("ZC_RUN_SAMPLE") else {
        return;
    };
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("Workspace.zcwork");
    std::fs::copy(source, &path).unwrap();
    let mut db = Workspace::open(&path).unwrap();
    let mut state = db.snapshot().unwrap();
    state["stream_id"] = json!("native");
    state["project_id"] = json!("local");
    state["project_name"] = json!("Workspace");
    let run = db.run_view("").unwrap();
    assert_eq!(run["turns"].as_array().unwrap().len(), 6);
    assert!(run["initial"].get("private").is_none());
    let mut app = Studio::new(Source::Local(path));
    app.preview = true;
    app.apply_preview(json!({"type":"project_state","data":state,"run":run}));
    let mut h = Harness::builder()
        .with_size(vec2(1390., 842.))
        .renderer(as_app())
        .build_state(|ctx, a: &mut Studio| a.draw(ctx), app);
    let save = std::path::PathBuf::from(std::env::var_os("ZC_NATIVE_PICTURES").unwrap());
    let shot = |h: &mut Harness<'_, Studio>, key: &str| {
        h.run_steps(4);
        h.render()
            .unwrap()
            .save(save.join(format!("native-{key}.png")))
            .unwrap();
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(25);
    while !h.state().art_ready() {
        h.step();
        assert!(
            std::time::Instant::now() < deadline,
            "Animation atlas did not load"
        );
        std::thread::park_timeout(std::time::Duration::from_millis(3));
    }
    assert!(h.state().art_ready());
    shot(&mut h, "overview");
    for name in [
        "Crew",
        "Customize codex",
        "Cobalt for codex",
        "Overview",
    ] {
        h.get_by_label(name).click();
        h.run_steps(4);
    }
    shot(&mut h, "tinted");
    for (label, file) in [
        ("Review changes", "review"),
        ("Source", "source"),
        ("Tests", "tests"),
        ("Experiments", "experiments"),
        ("Handoffs", "handoffs"),
        ("Live", "flow"),
        ("Board", "one"),
        ("Overview", "home"),
        ("Light", "day"),
    ] {
        h.get_by_label(label).click();
        shot(&mut h, file);
    }
    h.set_size(vec2(640., 540.));
    shot(&mut h, "small");
}

/// Every page opens in a look with its controls in place. Set
/// ZC_NATIVE_PICTURES to a folder to keep a picture of each.
/// Two chats, with a conversation in the one on screen.
fn chat(app: &mut Studio) {
    let now = since_epoch();
    let mut settings = app.settings.clone();
    settings["last_session"] = json!("team");
    settings["sessions"] =
        json!([{"id":"team","title":"General"},{"id":"poster","title":"Poster wording"}]);
    app.apply_preview(json!({"type":"settings","data":settings}));
    for (n, (who, minutes, text)) in [
        ("user", 34., "Does the compact layout read fewer records on a cold start too?"),
        (
            "codex",
            31.,
            "Yes. Forty paired runs agree:\n- Cold start: **31% fewer** records\n- Warm start: 29% fewer\n\nMost of the saving comes from `read_index()`, which no longer runs twice.",
        ),
        (
            "gemini",
            12.,
            "I checked the control group. The saving holds when the task family changes.\n```\ntrial    612 records\ncontrol  887 records\n```",
        ),
        ("user", 3., "Good. @opus check the wording on the poster before we show this."),
    ]
    .into_iter()
    .enumerate()
    {
        app.live.chat(json!({"id":n+1,"channel":"team","sender":who,"text":text,"time":now-60.*minutes}));
    }
    app.runtime["jobs"].as_array_mut().unwrap().push(json!({
        "agent":"opus","state":"running","chat":1,"title":"Answer in General","tool":"Read","phase":"project","started":now-48.
    }));
}
/// How each agent runs, and what the room recorded about it.
fn profiles(app: &mut Studio) {
    let agents = [
        ("codex", "codex", "high", "Finds where the time goes before anyone touches code. Measures every claim twice.",
            json!([{"name":"evidence","phase":"review"},{"name":"benchmarks","phase":"project"}]), 42, 7_560_000),
        ("gemini", "gemini", "medium", "Turns a finding into a tested change the same afternoon.", json!([]), 31, 4_030_000),
        ("opus", "opus", "xhigh", "Reviews every change against a clean build and says plainly what is missing.",
            json!([{"name":"code-review","phase":"review"}]), 18, 5_220_000),
    ];
    let mut usage = Vec::new();
    for (name, engine, effort, role, skills, turns, ms) in agents {
        app.runtime["agents"][name] = json!({"state":"working","engine":engine,"effort":effort,"role":role,"skills":skills});
        usage.push(json!({"actor":name,"turns":turns,"ms":ms,"bytes":0,"reported":turns}));
    }
    app.apply_preview(json!({"type":"management","data":{"audit":{"project_id":"lab"},"usage":usage}}));
}
/// Folders of the project, and changes that some of its tasks made.
fn folders(app: &mut Studio) {
    app.settings["folders"] =
        json!([{"path":"D:/Dev/Projects/Studio"},{"path":"D:/Dev/Projects/study-bench"}]);
    let mut tasks: Vec<_> = app.board.all.values().map(|c| c.data.clone()).collect();
    for t in &mut tasks {
        let path = match t["id"].as_str().unwrap() {
            "0000001d" => "src/index/read.rs",
            "0000001e" => "poster/layout.css",
            "0000001f" => "study/control.py",
            _ => continue,
        };
        t["edit"] = json!({"task":t["id"],"base":"4f1c22d09a77","path":path,"published":null});
    }
    app.apply_preview(json!({"type":"project_state","data":{"stream_id":"preview","project_id":"lab","rev":77,"tasks":tasks}}));
}
/// A review of three files, one of them only for reading.
fn change_review() -> serde_json::Value {
    let source = "use std::fs;\n\n/// Records of one study, in the order they were written.\npub fn read_index(path: &Path) -> Result<Index> {\n    let bytes = fs::read(path)?;\n    let first = parse(&bytes)?;\n    let second = parse(&bytes)?;\n    Ok(Index { first, second })\n}\n";
    let after = "use std::fs;\n\n/// Records of one study, in the order they were written.\npub fn read_index(path: &Path) -> Result<Index> {\n    let bytes = fs::read(path)?;\n    let records = parse(&bytes)?;\n    let count = records.len();\n    let keys = records.iter().map(|r| r.key).collect();\n    Ok(Index { records, keys, count })\n}\n";
    json!({"kind":"review","task":"0000001d","base":"4f1c22d09a77","fingerprint":"f1","submitted":"5f1c",
        "approved":null,"root":"D:/Dev/Projects/Studio",
        "request":"Read the index once on a cold start.","editor":"codex","reviewer":"opus",
        "proof":"Forty paired runs agree. The compact layout reads 31% fewer records.",
        "versions":[
            {"path":"src/index/read.rs","source":source,"candidate":after,"editable":true},
            {"path":"src/index/cache.rs","source":"const LIMIT: usize = 64;\n","candidate":"const LIMIT: usize = 128;\nconst SHARDS: usize = 4;\n","editable":true},
            {"path":"tests/read.rs","source":"#[test]\nfn reads() {}\n","candidate":"#[test]\nfn reads() {}\n","editable":false}],
        "tests":{"suite":"cargo","comparable":true,"before":{"tests":212,"pass":212,"passed":true,"ms":8120},
            "after":{"tests":212,"pass":212,"passed":true,"ms":7480,"log":"test result: ok. 212 passed"}}})
}
/// The app in a window of `size` with its art loaded.
fn ready(app: Studio, pictures: bool, size: eframe::egui::Vec2) -> Harness<'static, Studio> {
    /// Long enough for small movements to end within a few frames.
    const LONG: f32 = 0.25;
    paced(app, pictures, size, LONG)
}
/// The same with `pace` seconds from one frame to the next.
fn paced(
    app: Studio,
    pictures: bool,
    size: eframe::egui::Vec2,
    pace: f32,
) -> Harness<'static, Studio> {
    let build = Harness::builder().with_size(size).with_step_dt(pace);
    let build = if pictures {
        build.renderer(as_app())
    } else {
        build
    };
    let mut h = build.build_state(|ctx, app: &mut Studio| app.draw(ctx), app);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
    while !h.state().art_ready() {
        h.step();
        assert!(std::time::Instant::now() < deadline, "Art did not load");
        std::thread::park_timeout(std::time::Duration::from_millis(3));
    }
    h
}
/// Reviews a change, then asks for one, with the controls live.
fn files_at_work(name: &str, look: Appearance) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let mut app = example();
    app.set_appearance(look);
    folders(&mut app);
    let mut h = ready(app, save.is_some(), eframe::egui::vec2(1400., 860.));
    let shot = |h: &mut Harness<'_, Studio>, state: &str| {
        h.run_steps(24);
        if let Some(dir) = &save {
            let file = format!("{name}-files-{state}.png");
            h.render().unwrap().save(dir.join(file)).unwrap();
        }
    };
    let open = |h: &mut Harness<'_, Studio>, data| {
        h.state_mut().preview = true;
        h.state_mut()
            .apply_preview(json!({"type":"files","stream":"preview","data":data}));
        h.state_mut().detach();
        h.run_steps(4);
    };
    open(&mut h, change_review());
    h.get_by_label("Inspect  src/index/cache.rs").click();
    h.run_steps(4);
    h.get_by_label("Viewed  src/index/cache.rs");
    h.get_by_label("Viewed  src/index/read.rs").click();
    h.run_steps(4);
    let note = h.get_by_label("Review note");
    note.focus();
    note.type_text("Counts match the trace.");
    shot(&mut h, "review");
    h.get_by_label("Compare tests").click();
    h.run_steps(4);
    h.get_by_label("Trust and run once");
    shot(&mut h, "tests");

    open(
        &mut h,
        json!({"kind":"list","base":"4f1c22d09a77","folder":"src","skipped":2,"entries":[
            {"name":"index","path":"src/index","folder":true},
            {"name":"lib.rs","path":"src/lib.rs","folder":false},
            {"name":"study.rs","path":"src/study.rs","folder":false}]}),
    );
    open(
        &mut h,
        json!({"kind":"preview","path":"src/lib.rs","base":"4f1c22d09a77","blob":"b","mode":"100644",
            "source":"//! Tools for running a paired study.\n\npub mod index;\npub mod study;\n\npub use study::Study;\n"}),
    );
    h.get_by_label("Add for editing").click();
    h.run_steps(4);
    let request = h.get_by_label("Change request");
    request.focus();
    request.type_text("Export the index too.");
    shot(&mut h, "request");
}
#[test]
fn comic_files() {
    files_at_work("comic", look(Style::Comic, false, false));
}
#[test]
fn console_files() {
    files_at_work("console", look(Style::Console, true, false));
}
/// Looks through the past and the settings, with the controls live.
fn past_and_settings(name: &str, look: Appearance) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let mut app = example();
    app.set_appearance(look);
    app.runtime["limits"]["parallel_agents"] = json!(3);
    let now = since_epoch();
    app.runtime["jobs"].as_array_mut().unwrap().extend([
        json!({"task_id":"00000017","agent":"codex","phase":"project","state":"queued",
            "title":"Isolate the window resize cost","remaining":90}),
        json!({"task_id":"0000001c","agent":"gemini","phase":"review","state":"failed",
            "title":"Confirm the test corpus","reason":"The provider closed the connection."}),
    ]);
    app.apply_preview(json!({"type":"management","data":{
        "audit":{"project_id":"lab","enabled":true,"config":{"interval_minutes":30}},
        "usage":[
            {"actor":"codex","turns":42,"ms":7_560_000,"bytes":812_400,"reported":42},
            {"actor":"gemini","turns":31,"ms":4_030_000,"bytes":402_100,"reported":30},
            {"actor":"opus","turns":18,"ms":5_220_000,"bytes":655_800,"reported":18}],
        "projects":[{"id":"lab","name":"Studio trials"},{"id":"site","name":"Website"}],
        "receipts":[
            {"id":91,"attempt":91,"task":"0000001d","actor":"codex","phase":"work","reason":"assigned","bytes":18_240,"time":now-1_860.,
                "reply":{"model":"gpt-6.3-astra","reported_model":"gpt-6.3-astra","ms":180_400,"tools":["Read","Bash"],
                    "report":{"decision":"deliver","to":"opus","text":"The cold trace is ready. A second pass reads the same records."}}},
            {"id":90,"attempt":90,"question":"Which layout reads fewer records?","actor":"opus","phase":"chat","reason":"question","bytes":4_120,"time":now-5_400.,
                "reply":{"model":"claude-opus-5-5","ms":21_300,"report":{"decision":"answer","text":"The compact one, by 31%."}}}],
        "records":[
            {"id":1,"kind":"decision","actor":"user","time":now-9_000.,"state":"saved","pinned":1,"revision":"r71","text":"Compare layouts on forty paired runs, never on one."},
            {"id":2,"kind":"memory","actor":"codex","time":now-90_000.,"state":"saved","pinned":0,"revision":"r64","text":"The corpus must carry a licence on file."},
            {"id":3,"kind":"spec","actor":"user","time":now-200_000.,"state":"saved","pinned":1,"revision":"r12","text":"Both arms of a trial get the same budget."},
            {"id":4,"kind":"request","actor":"gemini","time":now-600.,"state":"open","to":"user","revision":"r75","text":"May the trial use the second corpus?"}]}}));
    let mut h = ready(app, save.is_some(), eframe::egui::vec2(1400., 860.));
    h.state_mut().detach();
    let shot = |h: &mut Harness<'_, Studio>, state: &str| {
        h.run_steps(24);
        if let Some(dir) = &save {
            let file = format!("{name}-{state}.png");
            h.render().unwrap().save(dir.join(file)).unwrap();
        }
    };
    h.get_by_label("History").click();
    h.run_steps(4);
    h.get_by_label("Earlier").click();
    h.run_steps(4);
    h.get_by_label_contains("Handoff, ").click();
    shot(&mut h, "past");
    h.get_by_label_contains("Blockers").click();
    h.run_steps(4);
    assert!(h.query_by_label_contains("Handoff, ").is_none());
    h.get_by_label_contains("Blocked, ");
    h.get_by_label("Open task").click();
    h.run_steps(4);
    h.get_by_label("Settings").click();
    shot(&mut h, "choices");
    h.get_by_label("Back up").click();
    h.run_steps(4);
    h.get_by_label("Create verified backup");
    for (page, tabs) in [
        (
            "Settings",
            &[
                "Manager", "Goals", "Agents", "Limits", "Work queue", "Projects", "Backups",
                "Connections", "Tools", "Server",
            ][..],
        ),
        (
            "History",
            &["Activity", "Decisions", "Memory", "Spec", "Requests"],
        ),
    ] {
        // The comic's page has its name as a title as well.
        h.get_all_by_label(page).next().unwrap().click();
        h.run_steps(4);
        for tab in tabs {
            h.get_all_by_label(tab).next().unwrap().click();
            shot(&mut h, &tab.to_lowercase().replace(' ', "-"));
        }
    }
}
#[test]
fn comic_past_and_settings() {
    past_and_settings("comic", look(Style::Comic, false, false));
}
#[test]
fn console_past_and_settings() {
    past_and_settings("console", look(Style::Console, true, false));
}
/// Opens tasks in every state, the task forms and the dialogs.
fn tasks_and_dialogs(name: &str, look: Appearance) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let mut app = example();
    app.set_appearance(look);
    chat(&mut app);
    let mut h = ready(app, save.is_some(), eframe::egui::vec2(1400., 860.));
    h.state_mut().detach();
    let shot = |h: &mut Harness<'_, Studio>, state: &str| {
        h.run_steps(24);
        if let Some(dir) = &save {
            let file = format!("{name}-task-{state}.png");
            h.render().unwrap().save(dir.join(file)).unwrap();
        }
    };
    for (title, state) in [
        ("Isolate the window resize cost", "open"),
        ("Measure transfer to a new task", "working"),
        ("Confirm the test corpus", "blocked"),
        ("Compare memory layouts", "review"),
        ("Preserve the raw logs", "done"),
    ] {
        h.get_all_by_label(title).next().unwrap().click();
        shot(&mut h, state);
        if state == "open" {
            h.set_size(eframe::egui::vec2(640., 540.));
            shot(&mut h, "narrow");
            h.set_size(eframe::egui::vec2(1400., 860.));
            h.run_steps(4);
            h.get_by_label("Edit").click();
            shot(&mut h, "edit");
            h.get_by_label("Discard").click();
            h.run_steps(4);
        }
        // Cards that wait for the owner open on their own page.
        let waits = h.state().page == zerocollab::studio::Page::Review;
        let back = if waits { "Board" } else { "All tasks" };
        if h.query_by_label(back).is_some() {
            h.get_by_label(back).click();
            h.run_steps(4);
        }
    }
    h.get_by_label_contains("New task").click();
    shot(&mut h, "new");
    h.get_by_label("Discard").click();
    h.run_steps(4);
    h.get_by_label_contains("Search").click();
    shot(&mut h, "search");
    h.key_press(eframe::egui::Key::Escape);
    h.run_steps(4);
    h.get_by_label("Team").click();
    h.run_steps(4);
    h.get_by_label("Add teammate").click();
    shot(&mut h, "teammate");
}
#[test]
fn comic_tasks_and_dialogs() {
    tasks_and_dialogs("comic", look(Style::Comic, false, false));
}
#[test]
fn console_tasks_and_dialogs() {
    tasks_and_dialogs("console", look(Style::Console, true, false));
}
/// Opens the windows that Chat and Settings keep, then the personal
/// workspace, which has no room behind it.
fn windows_and_workspace(name: &str, look: Appearance) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let mut app = example();
    app.set_appearance(look);
    chat(&mut app);
    app.settings["materials"] = json!([
        {"post":12,"name":"cold-trace.txt","channel":"General","size":18_240,"notes":2},
        {"post":9,"name":"layout.png","channel":"General","size":240_500,"notes":0}]);
    let mut h = ready(app, save.is_some(), eframe::egui::vec2(1400., 860.));
    h.state_mut().detach();
    let shot = |h: &mut Harness<'_, Studio>, state: &str| {
        h.run_steps(8);
        if let Some(dir) = &save {
            let file = format!("{name}-window-{state}.png");
            h.render().unwrap().save(dir.join(file)).unwrap();
        }
    };
    h.get_by_label("Chat").click();
    h.run_steps(4);
    for (entry, state) in [
        ("Attachments", "files"),
        ("Shared browser", "browser"),
        ("Web research", "web"),
    ] {
        h.get_by_label("More").click();
        h.run_steps(4);
        h.get_by_label(entry).click();
        shot(&mut h, state);
        h.get_by_label("Done").click();
        h.run_steps(4);
    }
    #[cfg(windows)]
    {
        h.get_by_label("Voice").click();
        shot(&mut h, "voice");
        h.get_by_label("Back to draft").click();
        h.run_steps(4);
    }
    h.get_by_label("Settings").click();
    h.run_steps(4);
    h.get_by_label("Connections").click();
    h.run_steps(4);
    h.get_by_label("Pop out live status").click();
    shot(&mut h, "monitor");
    let folder = std::env::temp_dir().join(format!("zerocollab-{name}-{}", std::process::id()));
    let mut app = Studio::new(Source::Local(folder.join("Workspace.zcwork")));
    app.preview = true;
    app.set_appearance(look);
    let mut h = ready(app, save.is_some(), eframe::egui::vec2(1400., 860.));
    shot(&mut h, "own-overview");
    for page in ["Live", "Board", "Journal", "Crew"] {
        h.get_by_label(page).click();
        shot(&mut h, &format!("own-{}", page.to_lowercase()));
    }
}
#[test]
fn comic_windows_and_workspace() {
    windows_and_workspace("comic", look(Style::Comic, false, false));
}
#[test]
fn console_windows_and_workspace() {
    windows_and_workspace("console", look(Style::Console, true, false));
}
fn every_page(name: &str, look: Appearance, size: eframe::egui::Vec2) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let mut app = example();
    app.set_appearance(look);
    app.runtime["goal"] = json!({"status":"active","id":"goal","owner":"codex",
        "text":"Show whether memory carries over to a new kind of task"});
    folders(&mut app);
    chat(&mut app);
    let mut h = ready(app, save.is_some(), size);
    for (page, control) in [
        ("Home", "Switch project"),
        ("Board", "List"),
        ("Chat", "Ask team"),
        ("Live", "Tool activity"),
        ("Files", "Browse files"),
        ("Team", "Customize codex"),
        ("History", "Refresh"),
        ("Settings", "Refresh"),
    ] {
        if page == "Team" {
            // The room's own record replaces the sample activity on Live.
            profiles(h.state_mut());
        }
        h.get_by_label(page).click();
        h.run_steps(4);
        if let Some(dir) = &save {
            let file = format!("{name}-{}.png", page.to_lowercase());
            h.render().unwrap().save(dir.join(file)).unwrap();
        }
        assert!(
            h.query_all_by_label(control).next().is_some(),
            "{control} is missing from {page}"
        );
        if page == "Team" && look.style == Style::Comic {
            h.get_by_label("Customize gemini").click();
            h.run_steps(4);
            h.get_by_label("High effort for gemini");
            if let Some(dir) = &save {
                let file = format!("{name}-team-back.png");
                h.render().unwrap().save(dir.join(file)).unwrap();
            }
        }
    }
}
fn look(style: Style, light: bool, night: bool) -> Appearance {
    Appearance {
        style,
        light,
        night,
    }
}
/// The usual window, and the smallest the app allows.
const WIDE: eframe::egui::Vec2 = eframe::egui::vec2(1400., 860.);
const SMALL: eframe::egui::Vec2 = eframe::egui::vec2(620., 440.);
/// A window between the two, where the frame leaves out some of its parts.
const MEDIUM: eframe::egui::Vec2 = eframe::egui::vec2(800., 760.);
#[test]
fn comic_small_pages() {
    every_page("comic-small", look(Style::Comic, false, false), SMALL);
}
#[test]
fn console_small_pages() {
    every_page("console-small", look(Style::Console, true, false), SMALL);
}
/// Taking a teammate off the team, from its card and from Settings.
fn leaving(name: &str, look: Appearance, size: eframe::egui::Vec2) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let picture = |h: &mut Harness<'static, Studio>, part: &str| {
        if let Some(dir) = &save {
            let file = dir.join(format!("{name}-leave-{part}.png"));
            h.render().unwrap().save(file).unwrap();
        }
    };
    let mut app = example();
    app.set_appearance(look);
    profiles(&mut app);
    app.runtime["responders"]["configured"] = json!({"lead":"codex","backup":"opus"});
    app.runtime["release_manager"] = json!("codex");
    let mut h = ready(app, save.is_some(), size);
    h.get_by_label("Team").click();
    h.run_steps(4);
    if look.style == Style::Comic {
        h.get_by_label("Customize codex").click();
        h.run_steps(4);
    }
    picture(&mut h, "team");
    // In a low window the key lies below the edge.
    h.get_by_label("Remove codex from the team")
        .click_accesskit();
    h.run_steps(4);
    h.get_by_label_contains("Looking at its open work");
    let stream = h.state().board.stream.clone();
    let facts = json!({"agent":"codex","working":false,"decision":null,"goal":true,"cards":3,"questions":1,"requests":2,
        "folders":[{"path":"C:/Users/You/AppData/Local/ZeroCollab/Team/worktrees/06c4685e87414ffcfcbc584a",
            "branch":"zerocollab/06c4685e87414ffcfcbc584a","uncommitted":2,"unmerged":1}]});
    h.state_mut()
        .apply_preview(json!({"type":"resource","op":"member","stream":stream,"data":facts}));
    h.run_steps(4);
    picture(&mut h, "ask");
    for said in [
        "3 open cards lose their owner",
        "Opus takes over the goal",
        "Its right to update ZeroCollab ends",
        "2 uncommitted changes and 1 commit that is not",
        "Opus leads the team from then on",
    ] {
        h.get_by_label_contains(said);
    }
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(4);
    assert!(h.query_by_label("Cancel").is_none());
    h.get_by_label("Settings").click();
    h.run_steps(4);
    h.get_by_label("Agents").click();
    h.run_steps(4);
    picture(&mut h, "settings");
    assert_eq!(h.query_all_by_label("Remove agent").count(), 3);
}
#[test]
fn comic_leaving() {
    leaving("comic", look(Style::Comic, false, false), WIDE);
    leaving("comic-small", look(Style::Comic, false, false), SMALL);
}
#[test]
fn comic_night_leaving() {
    leaving("comic-night", look(Style::Comic, false, true), WIDE);
}
#[test]
fn console_leaving() {
    leaving("console", look(Style::Console, true, false), WIDE);
    leaving("console-small", look(Style::Console, true, false), SMALL);
}
#[test]
fn console_black_leaving() {
    leaving("console-black", look(Style::Console, false, false), WIDE);
}
/// Teams that were kept, as the room lists them.
fn kept_teams() -> serde_json::Value {
    let claude = |effort: &str, role: &str| json!({"engine":"opus","model":"claude-opus-5-6","effort":effort,"role":role});
    json!([
        {"id":"claude","name":"Claude team","lead":"opus","backup":"claude-voice",
            "agents":{"claude-review":claude("max","Reviews what is finished."),"claude-screen":claude("max","Draws the pages."),
                "claude-voice":claude("max","Builds the room."),"opus":claude("max","Leads the team."),
                "neon":{"engine":"gemini","role":"Draws the pictures.","paused":true}},
            "looks":{"neon":[1,3],"claude-review":[2,1],"claude-screen":[1,7],"claude-voice":[2,8],"opus":[0,2]}},
        {"id":"small","name":"Three providers, one of each, for small and quick questions","lead":"","backup":"",
            "agents":{"codex":{"engine":"codex","effort":"high"},"gemini":{"engine":"gemini"},"opus":{"engine":"opus"}},"looks":{}},
    ])
}
fn presets(name: &str, look: Appearance, size: eframe::egui::Vec2) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let shot = |h: &mut Harness<'static, Studio>, state: &str| {
        h.run_steps(6);
        if let Some(dir) = &save {
            let file = dir.join(format!("{name}-presets-{state}.png"));
            h.render().unwrap().save(file).unwrap();
        }
    };
    let mut app = example();
    app.set_appearance(look);
    profiles(&mut app);
    app.runtime["responders"]["configured"] = json!({"lead":"codex","backup":"opus"});
    let projects = json!([{"id":"lab","name":"Studio trials","path":"","active":1,"archived":0}]);
    app.apply_preview(json!({"type":"management","data":{"audit":{"project_id":"lab"},"usage":[],"presets":kept_teams(),"projects":projects}}));
    let mut h = ready(app, save.is_some(), size);
    h.state_mut().detach();
    h.get_by_label("Team").click();
    shot(&mut h, "team");
    h.get_by_label("Team presets").click_accesskit();
    shot(&mut h, "list");
    let kept = "5 teammates. Opus leads, Claude-voice is backup. Neon is stopped.";
    h.get_by_label(kept);
    h.get_by_label("Rename: Claude team").click_accesskit();
    shot(&mut h, "rename");
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(4);
    h.get_by_label("Save this team over it: Claude team")
        .click_accesskit();
    shot(&mut h, "change");
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(4);
    h.get_by_label("Delete: Claude team").click_accesskit();
    shot(&mut h, "delete");
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(4);
    // Without the room the question about open work stays unanswered.
    h.state_mut().preview = true;
    h.run_steps(2);
    h.state_mut().preview = false;
    h.get_by_label("Use here: Claude team").click_accesskit();
    h.run_steps(2);
    h.state_mut().preview = true;
    shot(&mut h, "use-asking");
    let stream = h.state().board.stream.clone();
    let none = |who: &str| json!({"agent":who,"working":false,"decision":null,"goal":false,"cards":0,"questions":0,"requests":0,"folders":[]});
    let mut codex = none("codex");
    codex["cards"] = json!(3);
    codex["goal"] = json!(true);
    codex["folders"] = json!([{"path":"C:/Users/You/AppData/Local/ZeroCollab/Team/worktrees/06c4685e87414ffcfcbc584a",
        "branch":"zerocollab/06c4685e87414ffcfcbc584a","uncommitted":2,"unmerged":1}]);
    h.state_mut().apply_preview(
        json!({"type":"resource","op":"members","stream":stream,"data":[codex, none("gemini")]}),
    );
    h.state_mut().runtime["jobs"] = json!([]);
    shot(&mut h, "use");
    for said in [
        "Joins the team",
        "Gemini, default model, default effort, stopped",
        "Claude, claude-opus-5-6, max effort, another role, another look",
        "3 open cards lose their owner",
        "Opus takes over the goal",
        "2 uncommitted changes and 1 commit that is not",
        "Opus leads, Claude-voice is backup",
    ] {
        h.get_by_label_contains(said);
    }
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(4);
    h.get_by_label("Close").click_accesskit();
    h.run_steps(4);
    assert!(h.query_by_label("Close").is_none());
    h.state_mut().preview = false;
    h.get_by_label("Settings").click();
    h.run_steps(4);
    h.get_by_label("Agents").click();
    shot(&mut h, "settings");
    h.get_by_label("Team presets");
    h.get_by_label("Projects").click();
    h.run_steps(4);
    h.get_by_label("Team to start with").click_accesskit();
    h.run_steps(4);
    h.get_by_label("Claude team").click();
    shot(&mut h, "project");
    h.get_by_label(kept);

    // An empty team has a key for the presets only when there are some.
    let mut app = fresh(look);
    app.apply_preview(json!({"type":"management","data":{"audit":{"project_id":"new"},"usage":[],"presets":kept_teams()}}));
    let mut h = ready(app, save.is_some(), size);
    h.state_mut().detach();
    h.get_by_label("Team").click();
    shot(&mut h, "empty");
    h.get_by_label("Use a preset").click_accesskit();
    shot(&mut h, "empty-list");
    h.get_by_label("Use here: Claude team");
    assert!(h.query_by_label("Save team").is_none());
}
#[test]
fn comic_presets() {
    presets("comic", look(Style::Comic, false, false), WIDE);
    presets("comic-small", look(Style::Comic, false, false), SMALL);
}
#[test]
fn comic_night_presets() {
    presets("comic-night", look(Style::Comic, false, true), WIDE);
}
#[test]
fn console_presets() {
    presets("console", look(Style::Console, true, false), WIDE);
    presets("console-small", look(Style::Console, true, false), SMALL);
}
#[test]
fn console_black_presets() {
    presets("console-black", look(Style::Console, false, false), WIDE);
}
/// A project as it is right after it was created.
fn fresh(look: Appearance) -> Studio {
    let mut app = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    app.preview = true;
    app.set_appearance(look);
    app.apply_preview(json!({"type":"project_state","data":{"stream_id":"preview","project_id":"new","rev":1,"tasks":[]}}));
    app.settings = json!({"project_id":"new","project_name":"Fresh start","repository":"","last_session":"general",
        "sessions":[{"id":"general","title":"General"}]});
    app.runtime = json!({"project_id":"new","agents":{},"runs":[],"waiting":[],"jobs":[],"paused":true,
        "link":{},"goal":null,"limits":{"ready_task_wakes":1},"exceptions":{},
        "responders":{"lead":null,"configured":{"lead":"","backup":""}}});
    app.apply_preview(json!({"type":"management","data":{"audit":{"project_id":"new"},"usage":[],"records":[],
        "receipts":[],"activity":[],"projects":[{"id":"new","name":"Fresh start","path":"","active":1,"archived":0}]}}));
    app
}
/// Every page of a project that has nobody on its team yet.
fn empty_team(name: &str, look: Appearance, size: eframe::egui::Vec2) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let mut h = ready(fresh(look), save.is_some(), size);
    h.state_mut().detach();
    let shot = |h: &mut Harness<'static, Studio>, state: &str| {
        h.run_steps(6);
        if let Some(dir) = &save {
            let file = dir.join(format!("{name}-empty-{state}.png"));
            h.render().unwrap().save(file).unwrap();
        }
    };
    for page in [
        "Home", "Board", "Chat", "Live", "Files", "Team", "History", "Settings",
    ] {
        h.get_by_label(page).click();
        shot(&mut h, &page.to_lowercase());
    }
    for tab in ["Manager", "Goals", "Agents", "Projects"] {
        h.get_by_label(tab).click();
        shot(&mut h, &format!("settings-{}", tab.to_lowercase()));
    }
    // Run team says what is missing, and the key beside it opens the form.
    h.get_by_label("Home").click();
    h.run_steps(4);
    // The console has this key twice on Home.
    h.query_all_by_label("Run team").next().unwrap().click();
    shot(&mut h, "run");
    h.get_by_label("Nobody is on the team yet. Add a teammate first.");
    h.get_by_label("Add teammate").click();
    shot(&mut h, "add");
    h.get_by_label("Handle");
    assert!(h.query_by_label("Dismiss").is_none());
    // In a small window some keys are further down.
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(4);
    h.get_by_label("Board").click();
    h.run_steps(4);
    h.get_by_label_contains("New task").click();
    shot(&mut h, "task");
    h.get_by_label("Discard").click_accesskit();
    h.run_steps(4);

    // One provider alone cannot start a goal without a folder.
    h.state_mut().runtime["agents"] =
        json!({"zoe":{"engine":"opus","paused":false,"state":"idle"}});
    shot(&mut h, "one-board");
    h.get_by_label_contains("Without a project folder");
    h.get_by_label("Link folder");
    h.state_mut().settings["repository"] = json!("D:/Dev/Projects/Fresh");
    shot(&mut h, "one-folder");
    assert!(
        h.query_by_label_contains("Without a project folder")
            .is_none()
    );
    h.get_by_label("Settings").click();
    h.run_steps(4);
    h.get_by_label("Goals").click();
    h.run_steps(4);
    h.get_by_label("Peer review").click_accesskit();
    shot(&mut h, "one-review");
    h.get_by_label("Skip peer review").click_accesskit();
    h.run_steps(4);
    assert!(h.query_by_label("Skip peer review").is_none());
}
#[test]
fn comic_empty_team() {
    empty_team("comic", look(Style::Comic, false, false), WIDE);
}
#[test]
fn comic_small_empty_team() {
    empty_team("comic-small", look(Style::Comic, false, false), SMALL);
}
#[test]
fn comic_night_empty_team() {
    empty_team("comic-night", look(Style::Comic, false, true), WIDE);
}
#[test]
fn console_empty_team() {
    empty_team("console", look(Style::Console, true, false), WIDE);
}
#[test]
fn console_small_empty_team() {
    empty_team("console-small", look(Style::Console, true, false), SMALL);
}
#[test]
fn console_black_empty_team() {
    empty_team("console-black", look(Style::Console, false, false), WIDE);
}
/// What came back for review can be read without scrolling, also on a low screen.
#[test]
fn a_low_window_shows_the_submission() {
    const LOW: eframe::egui::Vec2 = eframe::egui::vec2(1264., 650.);
    /// Room for the start of a longer submission.
    const LINES: f32 = 200.;
    const SAID: &str = "Forty paired runs agree. The compact layout reads 31% fewer records.";
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    for (name, style) in [("comic", Style::Comic), ("console", Style::Console)] {
        let mut app = example();
        app.set_appearance(look(style, false, false));
        // The turn it came from, which the page tells about too.
        app.apply_preview(json!({"type":"management","data":{"audit":{"project_id":"lab"},"receipts":[
            {"id":92,"run":"r92","task":"0000001d","actor":"codex","phase":"work","time":since_epoch(),
                "reply":{"ms":71_400,"report":{"decision":"note","text":SAID}}}]}}));
        let mut h = ready(app, save.is_some(), LOW);
        let mut cards = h.get_all_by_label("Compare memory layouts");
        cards.next().unwrap().click();
        drop(cards);
        h.run_steps(16);
        if let Some(dir) = &save {
            let file = dir.join(format!("{name}-low-review.png"));
            h.render().unwrap().save(file).unwrap();
        }
        let text = h.get_by_label(SAID).rect();
        assert!(text.top() + LINES < LOW.y, "{name}: {text:?}");
    }
}
/// The key that sends a message stays on the page, whoever it names.
#[test]
fn the_send_key_fits() {
    const USUAL: eframe::egui::Vec2 = eframe::egui::vec2(1360., 800.);
    /// What a medium window has room for at 150% zoom.
    const ZOOMED: eframe::egui::Vec2 = eframe::egui::vec2(533., 507.);
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    for (name, style) in [("comic", Style::Comic), ("console", Style::Console)] {
        // Each window, and the room beside its page.
        let frame = if style == Style::Comic { 52. } else { 32. };
        let windows = [(USUAL, frame), (MEDIUM, 28.), (SMALL, 28.), (ZOOMED, 28.)];
        for (size, beside) in windows {
            let mut app = example();
            app.set_appearance(look(style, false, false));
            folders(&mut app);
            chat(&mut app);
            for who in ["codex", "gemini", "opus"] {
                app.runtime["agents"][who]["paused"] = json!(false);
            }
            app.runtime["agents"]["the-longest-named"] = json!({"state":"stopped","paused":true});
            let mut h = ready(app, save.is_some(), size);
            h.get_by_label("Chat").click();
            h.run_steps(4);
            for (route, words, caption) in [
                ("Team decision", "Do we ship it?", "Start · 3 agents"),
                ("Ask team", " @the-longest-named", "Ask @the-longest-na…"),
            ] {
                h.get_by_label(route).click();
                h.run_steps(4);
                let message = h.get_by_label("Message");
                message.focus();
                message.type_text(words);
                h.run_steps(4);
                if let Some(dir) = &save {
                    let file = format!("{name}-send-{}-{}.png", size.x, &route[..3]);
                    h.render().unwrap().save(dir.join(file)).unwrap();
                }
                let key = h.get_by_label(caption).rect();
                let edge = size.x - beside;
                assert!(key.right() <= edge, "{name} {size:?} {caption}: {key:?}");
            }
        }
    }
}
#[test]
fn comic_medium_pages() {
    every_page("comic-medium", look(Style::Comic, false, false), MEDIUM);
}
#[test]
fn console_medium_pages() {
    every_page("console-medium", look(Style::Console, false, false), MEDIUM);
}
#[test]
fn comic_pages() {
    every_page("comic", look(Style::Comic, false, false), WIDE);
}
#[test]
fn comic_night_pages() {
    every_page("comic-night", look(Style::Comic, false, true), WIDE);
}
#[test]
fn console_pages() {
    every_page("console", look(Style::Console, true, false), WIDE);
}
#[test]
fn console_black_pages() {
    every_page("console-black", look(Style::Console, false, false), WIDE);
}

/// Cards of every priority in every column: with an owner and without, at
/// work, failed, waiting for the owner, with tags and with marks.
fn priorities(app: &mut Studio) {
    const LEVELS: [&str; 5] = ["Urgent", "High", "Normal", "Low", "Someday"];
    const OWNERS: [&str; 5] = ["codex", "opus", "", "gemini", "claude-screen"];
    let now = since_epoch();
    let mut tasks = Vec::new();
    for (lane, status) in ["open", "working", "blocked", "review", "done"]
        .into_iter()
        .enumerate()
    {
        for (n, level) in LEVELS.into_iter().enumerate() {
            let id = lane * LEVELS.len() + n;
            let mut t = json!({"id":format!("{id:08x}"),"status":status,"priority":n + 1,
                "title":format!("{level} work that is {status}"),"owner":OWNERS[(lane + n) % OWNERS.len()],
                "next_action":"Compare both runs","updated":now - 500. * (id as f64 + 1.)});
            match status {
                "open" if n % 2 == 1 => t["labels"] = json!(["Research", "UX"]),
                "working" if n < 2 => {
                    t["job"] = json!({"id":format!("run-{id}"),"state":"running","tool":"Read","draft":"Reading the trace."});
                }
                "blocked" if n % 2 == 0 => {
                    t["job"] = json!({"state":"failed","reason":"The provider closed the connection."});
                }
                "blocked" => t["paths"] = json!(["study/measure.rs"]),
                "review" => {
                    t["reviewer"] = json!("user");
                    t["submitted"] = json!("5f1c");
                }
                _ => {}
            }
            tasks.push(t);
        }
    }
    app.apply_preview(json!({"type":"project_state","data":{"stream_id":"preview","project_id":"lab","rev":78,"tasks":tasks}}));
}
/// Every priority on the board and in the list, in both versions of a look
/// and in windows from wide to small. Then a board with one card open, one
/// that just changed and one that is dragged.
fn every_priority(name: &str, looks: [(&str, Appearance); 2]) {
    use eframe::egui::vec2;
    const TALL: f32 = 1300.;
    /// The second is the narrowest window with all columns side by side.
    const WINDOWS: [(&str, f32); 3] = [("wide", 1400.), ("columns", 990.), ("small", 620.)];
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let mut app = example();
    app.set_appearance(looks[0].1);
    priorities(&mut app);
    let mut h = ready(app, save.is_some(), vec2(WINDOWS[0].1, TALL));
    let shot = |h: &mut Harness<'_, Studio>, state: &str| {
        if let Some(dir) = &save {
            let file = format!("{name}{state}.png");
            h.render().unwrap().save(dir.join(file)).unwrap();
        }
    };
    for (version, look) in looks {
        // A preview keeps the look to itself.
        h.state_mut().preview = true;
        h.state_mut().set_appearance(look);
        h.state_mut().detach();
        for (key, place) in [("List", "board"), ("Columns", "list")] {
            for (window, width) in WINDOWS {
                h.set_size(vec2(width, TALL));
                h.run_steps(6);
                shot(&mut h, &format!("{version}-priority-{place}-{window}"));
                h.get_by_label("Someday work that is open");
            }
            h.set_size(vec2(WINDOWS[0].1, TALL));
            h.run_steps(4);
            h.get_by_label(key).click();
            h.run_steps(4);
        }
        h.get_by_label("Low work that is open").click();
        h.run_steps(8);
        let mut changed = h.state().board.all["00000005"].data.clone();
        changed["updated"] = json!(since_epoch());
        let rev = h.state().board.revision;
        let delta = json!({"stream_id":"preview","project_id":"lab","base":rev,"rev":rev + 1,
            "upsert":{"tasks":[changed]}});
        h.state_mut().board.delta(delta).unwrap();
        let card = h.get_by_label("Urgent work that is blocked").rect().center();
        h.drag_at(card);
        h.run_steps(1);
        h.hover_at(card + vec2(24., 40.));
        h.run_steps(2);
        shot(&mut h, &format!("{version}-priority-states"));
        h.drop_at(card);
        h.run_steps(2);
        h.get_by_label("Close").click();
        h.run_steps(4);
    }
}
#[test]
fn comic_priorities() {
    let looks = [("", false), ("-night", true)].map(|(v, night)| (v, look(Style::Comic, false, night)));
    every_priority("comic", looks);
}
#[test]
fn console_priorities() {
    let looks = [("", true), ("-black", false)].map(|(v, light)| (v, look(Style::Console, light, false)));
    every_priority("console", looks);
}

/// Projects as the room reports them: name, agents at work, tasks done, all
/// tasks, tasks to review, and whether the team runs.
type Project<'a> = (&'a str, &'a [&'a str], usize, usize, usize, bool);
const PROJECTS: [Project; 14] = [
    ("Studio trials", &["codex", "gemini", "opus"], 14, 40, 1, true),
    ("Garden", &["claude-screen"], 3, 9, 0, true),
    ("Attic", &[], 21, 21, 0, false),
    ("Measurements of the northern greenhouse, second season", &["codex", "gemini", "opus",
        "claude-voice", "claude-review", "claude-screen", "auditor"], 180, 412, 12, true),
    ("Poster", &[], 0, 0, 0, false),
    ("Field notes", &[], 5, 16, 3, false),
    ("Radio", &["opus", "auditor"], 1, 2, 0, true),
    ("Tide tables", &[], 8, 11, 0, true),
    ("Letters", &["gemini"], 30, 31, 2, true),
    ("Orchard", &[], 0, 7, 0, false),
    ("Clockwork", &[], 63, 70, 0, false),
    ("Winter garden", &["codex"], 2, 24, 0, true),
    ("Archive scans", &[], 9, 18, 0, false),
    ("Workshop", &["claude-voice", "opus"], 6, 13, 1, true),
];
fn overview(projects: &[Project]) -> Vec<serde_json::Value> {
    projects.iter().enumerate().map(|(i, (name, crew, done, total, reviews, runs))| {
        let work: Vec<_> = crew.iter()
            .map(|who| json!({"agent":who,"state":"running","task_id":"t","title":"Compare both runs"}))
            .collect();
        let mut jobs = work.clone();
        if *name == "Clockwork" {
            jobs.push(json!({"agent":"codex","state":"failed","task_id":"t","title":"Wind the spring"}));
        }
        let waiting: Vec<_> = (0..*reviews).map(|n| json!({"id":format!("review-{n}"),"kind":"review"})).collect();
        json!({"id":format!("p{i}"),"name":name,"path":format!("D:/Dev/{name}"),"paused":!runs,
            "members":crew.len(),"runs":work,"jobs":jobs,"waiting":waiting,"done":done,"total":total,
            "link":{"connected":runs}})
    }).collect()
}
/// The start window of a room with these projects, none of them open.
fn start_window(projects: &[Project]) -> Studio {
    let mut app = Studio::new(Source::Room {
        path: Default::default(),
        create: false,
    });
    app.preview = true;
    let rows = overview(projects);
    let mut known = rows.clone();
    known.push(json!({"id":"old","name":"Studio","archived":true}));
    for (kind, data) in [
        ("project_state", json!({"stream_id":"none","project_id":"","rev":0,"tasks":[]})),
        ("runtime_state", json!({"project_id":"","paused":true,"agents":{},"runs":[],"jobs":[],"waiting":[]})),
        ("management", json!({"audit":{"project_id":""},"projects":known})),
        ("overview", json!({"projects":rows})),
    ] {
        app.apply_preview(json!({"type":kind,"data":data}));
    }
    app
}
/// The start window with no project and with a few, in windows from wide to
/// small, the dialog of its last tile, and the same page while a project is
/// open.
fn every_start(name: &str, look: Appearance) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let shot = |h: &mut Harness<'_, Studio>, state: &str| {
        if let Some(dir) = &save {
            h.render().unwrap().save(dir.join(format!("{name}{state}.png"))).unwrap();
        }
    };
    let windows = [("wide", WIDE), ("medium", MEDIUM), ("small", SMALL)];
    for (count, some) in [("none", 0), ("one", 1), ("three", 3), ("many", PROJECTS.len())] {
        let mut app = start_window(&PROJECTS[..some]);
        app.set_appearance(look);
        let mut h = ready(app, save.is_some(), WIDE);
        for (window, size) in windows {
            h.set_size(size);
            h.run_steps(6);
            shot(&mut h, &format!("-{count}-{window}"));
            assert!(h.query_by_label("Board").is_none());
            h.get_by_label("Add a project");
            if some > 0 {
                h.get_by_label("Open Studio trials");
                h.get_by_label("1 to review in Studio trials");
                for who in ["codex", "gemini", "opus"] {
                    h.get_by_label(&format!("@{who} in Studio trials"));
                }
            }
        }
        if count == "none" || count == "three" {
            h.set_size(WIDE);
            h.run_steps(4);
            h.get_by_label("Add a project").click();
            h.run_steps(6);
            h.get_by_label("Create project");
            h.get_by_label("Restore");
            shot(&mut h, &format!("-{count}-add"));
            h.set_size(SMALL);
            h.run_steps(4);
            shot(&mut h, &format!("-{count}-add-small"));
            h.get_by_label("Cancel").click();
            h.run_steps(2);
            assert!(h.query_by_label("Create project").is_none());
        }
    }
    let mut app = example();
    app.set_appearance(look);
    let mut rows = overview(&PROJECTS);
    rows[0]["id"] = json!("lab");
    app.apply_preview(json!({"type":"overview","data":{"projects":rows}}));
    let mut h = ready(app, save.is_some(), WIDE);
    h.get_by_label("All projects").click();
    h.run_steps(6);
    shot(&mut h, "-open");
    h.get_by_label("2 to review in Studio trials");
    // Beside the name, where the tile has nothing else to press.
    let name = h.get_by_label("Open Studio trials").rect().center_top() + eframe::egui::vec2(0., 20.);
    h.drag_at(name);
    h.run_steps(1);
    h.drop_at(name);
    h.run_steps(4);
    h.get_by_label("Switch project");
}
#[test]
fn comic_start() {
    every_start("comic", look(Style::Comic, false, false));
}
#[test]
fn comic_night_start() {
    every_start("comic-night", look(Style::Comic, false, true));
}
#[test]
fn console_start() {
    every_start("console", look(Style::Console, true, false));
}
#[test]
fn console_black_start() {
    every_start("console-black", look(Style::Console, false, false));
}

/// Frames a second of the pictures taken of something that moves.
const RATE: f32 = 60.;
/// Keeps every `every`th of the next `frames` frames.
fn film(h: &mut Harness<'_, Studio>, name: &str, frames: usize, every: usize) {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    for i in 0..frames {
        h.step();
        if let Some(dir) = save.as_ref().filter(|_| i % every == 0) {
            let file = format!("film-{name}-{:03}.png", i / every);
            h.render().unwrap().save(dir.join(file)).unwrap();
        }
    }
}
/// The app with its motion on and nothing it sends going anywhere.
fn lively(look: Appearance) -> Harness<'static, Studio> {
    let mut app = example();
    app.set_appearance(look);
    chat(&mut app);
    let pictures = std::env::var_os("ZC_NATIVE_PICTURES").is_some();
    let size = eframe::egui::vec2(1370., 860.);
    let mut h = paced(app, pictures, size, 1. / RATE);
    h.state_mut().detach();
    h
}
const COMIC: Appearance = Appearance {
    style: Style::Comic,
    light: false,
    night: false,
};
const CONSOLE: Appearance = Appearance {
    style: Style::Console,
    light: true,
    night: false,
};
/// Turns to a page and watches it for a while.
fn turning(name: &str, look: Appearance, page: &str) {
    let mut h = lively(look);
    h.run_steps(60);
    let place = format!("{name}-{}", page.to_lowercase());
    h.get_by_label(page).click();
    film(&mut h, &format!("{place}-turn"), 40, 4);
    film(&mut h, &place, 100, 5);
}
/// The middle and the longest of `frames` frames, in milliseconds. `change`
/// runs before each one and counts towards it.
fn timed(
    h: &mut Harness<'_, Studio>,
    frames: usize,
    mut change: impl FnMut(&mut Studio, usize),
) -> (f64, f64) {
    let mut ms: Vec<f64> = (0..frames)
        .map(|i| {
            let start = std::time::Instant::now();
            change(h.state_mut(), i);
            h.step();
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    (ms[frames / 2], ms[frames - 1])
}
/// Prints how long the app takes to lay out and draw a frame while everything
/// moves. The graphics card's own time is not in it.
#[test]
#[ignore = "A measurement: run it alone, in the release profile"]
fn frame_times() {
    for (name, look) in [("comic", COMIC), ("console", CONSOLE)] {
        for page in ["Home", "Live", "Team", "Chat"] {
            let mut h = lively(look);
            h.run_steps(60);
            h.get_by_label(page).click();
            let turn = timed(&mut h, 36, |_, _| {});
            let after = timed(&mut h, 300, |_, _| {});
            println!(
                "{name} {page}: turning {:.2} median {:.2} worst, then {:.2} median {:.2} worst ms",
                turn.0, turn.1, after.0, after.1
            );
        }
    }
}
/// Prints how long a frame takes on a board of 500 tasks, at rest and when
/// every frame brings a task that changed.
#[test]
#[ignore = "A measurement: run it alone, in the release profile"]
fn large_board_times() {
    const TASKS: usize = 500;
    for (name, look) in [("comic", COMIC), ("console", CONSOLE)] {
        let mut h = lively(look);
        let kinds: Vec<_> = h
            .state()
            .board
            .all
            .values()
            .map(|c| c.data.clone())
            .collect();
        let task = |id: usize, kind: usize| {
            let mut t = kinds[kind % kinds.len()].clone();
            t["id"] = json!(format!("{id:08x}"));
            t
        };
        let tasks: Vec<_> = (0..TASKS).map(|k| task(k, k)).collect();
        let base = h.state().board.revision + 1;
        let full = json!({"stream_id":"preview","project_id":"lab","rev":base,"tasks":tasks});
        h.state_mut().board.reset(full).unwrap();
        assert_eq!(h.state().board.all.len(), TASKS);
        // The sample opens on the board.
        h.run_steps(60);
        let rest = timed(&mut h, 120, |_, _| {});
        let busy = timed(&mut h, 120, |app, i| {
            let rev = base + i as i64;
            let moved = task(i * 7 % TASKS, i * 7 + 1 + i);
            app.board
                .delta(json!({"stream_id":"preview","project_id":"lab","base":rev,"rev":rev + 1,
                    "upsert":{"tasks":[moved]}}))
                .unwrap();
        });
        println!(
            "{name} board of {TASKS}: at rest {:.2} median {:.2} worst, changing {:.2} median {:.2} worst ms",
            rest.0, rest.1, busy.0, busy.1
        );
    }
}
/// A message comes in, and then work is approved.
fn news(name: &str, look: Appearance) {
    let mut h = lively(look);
    h.get_by_label("Chat").click();
    h.run_steps(60);
    let text = "The poster now says **31% fewer records on a cold start**. The old line was wrong.";
    h.state_mut().live.chat(
        json!({"id":99,"channel":"team","sender":"opus","text":text,"time":since_epoch()}),
    );
    film(&mut h, &format!("{name}-news"), 40, 3);
    h.get_by_label_contains("old line was wrong");
    h.state_mut().congratulate();
    film(&mut h, &format!("{name}-approved"), 110, 8);
}
/// A dialog opens over the page.
fn dialog(name: &str, look: Appearance) {
    let mut h = lively(look);
    h.get_by_label("Chat").click();
    h.run_steps(60);
    h.get_by_label("More").click();
    h.run_steps(20);
    h.get_by_label("Attachments").click();
    film(&mut h, &format!("{name}-dialog"), 30, 3);
    // A field still answers where it is drawn once the dialog is in place.
    h.get_by_label("Web research").click();
    h.run_steps(3);
    h.get_by_label("Done").click();
    h.run_steps(3);
    assert!(h.query_by_label("Done").is_none());
}
#[test]
fn comic_dialog_moves() {
    dialog("comic", COMIC);
}
#[test]
fn console_dialog_moves() {
    dialog("console", CONSOLE);
}
#[test]
fn comic_home_moves() {
    turning("comic", COMIC, "Home");
}
#[test]
fn comic_live_moves() {
    turning("comic", COMIC, "Live");
}
#[test]
fn comic_team_moves() {
    turning("comic", COMIC, "Team");
}
#[test]
fn comic_news_moves() {
    news("comic", COMIC);
}
#[test]
fn console_home_moves() {
    turning("console", CONSOLE, "Home");
}
#[test]
fn console_news_moves() {
    news("console", CONSOLE);
}
