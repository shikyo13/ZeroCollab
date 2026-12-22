//! Explicit, local stdio sessions. Optional launch presets are device-local,
//! never taken from a project, a backup, a model response or a web page.
use super::*;
use anyhow::{Context, Result, ensure};
use egui::{ScrollArea, TextEdit, Ui};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
fn response(out: &mut impl Write, pipe: &mut impl BufRead, id: u32) -> Result<V> {
    loop {
        let mut line = String::new();
        pipe.read_line(&mut line)?;
        ensure!(
            line.ends_with('\n'),
            "Tool closed before completing its response"
        );
        let mut r: V = serde_json::from_str(&line)?;
        ensure!(r["jsonrpc"] == "2.0", "Unknown response format");
        if let Some(method) = r["method"].as_str() {
            if !r["id"].is_null() {
                let reply = if method == "ping" {
                    json!({"jsonrpc":"2.0","id":r["id"],"result":{}})
                } else {
                    json!({"jsonrpc":"2.0","id":r["id"],"error":{"code":-32601,"message":"Method not found"}})
                };
                send(out, reply)?;
            }
            continue;
        }
        ensure!(
            r["id"] == id && r["method"].is_null(),
            "Unexpected tool response"
        );
        ensure!(
            r["error"].is_null(),
            "Tool request failed. {}",
            field(&r["error"], "message")
        );
        ensure!(r["result"].is_object(), "Missing tool result");
        return Ok(r["result"].take());
    }
}
fn send(out: &mut impl Write, packet: V) -> Result<()> {
    let mut data = serde_json::to_vec(&packet)?;
    data.push(b'\n');
    out.write_all(&data)?;
    out.flush()?;
    Ok(())
}
// A cursor belongs to the process that issued it. On explicit expansion,
// rediscover within one fresh session and consume only its own cursors.
// A tool call never does a tools/list round trip.
fn catalogue(mut tx: impl Write, mut rx: impl BufRead, full: bool) -> Result<V> {
    let mut tools = Vec::new();
    let mut names = std::collections::HashSet::new();
    let mut seen = std::collections::HashSet::new();
    let mut params = json!({});
    let mut id = 2u32;
    loop {
        send(
            &mut tx,
            json!({"jsonrpc":"2.0","id":id,"method":"tools/list","params":params}),
        )?;
        let mut page = response(&mut tx, &mut rx, id)?;
        let entries = page["tools"].as_array_mut().context("Missing tools")?;
        for item in entries.iter() {
            let key = field(item, "name");
            ensure!(
                !key.is_empty() && names.insert(key.to_owned()),
                "Missing or duplicate tool name"
            );
        }
        tools.append(entries);
        if page["nextCursor"].is_null() {
            let mut out = json!({"partial":false});
            out["tools"] = V::Array(tools);
            return Ok(out);
        }
        let cursor = page["nextCursor"]
            .as_str()
            .context("Expected an opaque cursor")?;
        ensure!(
            seen.insert(cursor.to_owned()),
            "Invalid or repeated catalog cursor"
        );
        if !full {
            let mut out = json!({"partial":true});
            out["tools"] = V::Array(tools);
            return Ok(out);
        }
        params = json!({"cursor":cursor});
        id = id.wrapping_add(1);
    }
}
fn exchange(mut tx: impl Write, mut rx: impl BufRead, tool: &str, args: V) -> Result<V> {
    send(
        &mut tx,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"zerocollab","version":env!("CARGO_PKG_VERSION")}}}),
    )?;
    let meta = response(&mut tx, &mut rx, 1)?;
    ensure!(
        matches!(
            field(&meta, "protocolVersion"),
            "2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05"
        ) && meta["capabilities"]["tools"].is_object(),
        "Incompatible MCP server"
    );
    send(
        &mut tx,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )?;
    if tool.is_empty() {
        let mut list = catalogue(&mut tx, &mut rx, args == true)?;
        list["server"] = meta["serverInfo"].clone();
        return Ok(list);
    }
    ensure!(args.is_object(), "Enter a JSON object");
    send(
        &mut tx,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":args}}),
    )?;
    response(&mut tx, &mut rx, 2)
}
fn call(
    path: &Path,
    params: &str,
    tool: &str,
    args: V,
    cancel: &AtomicBool,
    folder: &Path,
) -> Result<V> {
    let mut cmd = Command::new(path);
    cmd.args(params.lines().filter(|s| !s.is_empty()))
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::providers::inherit_tools(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn()?;
    #[cfg(windows)]
    let guard = match crate::runner::platform::job(&child) {
        Ok(v) => v,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    let input = child.stdin.take().context("Missing tool input")?;
    let output = child.stdout.take().context("Missing tool output")?;
    let errors = child.stderr.take().context("Missing diagnostic pipe")?;
    #[cfg(windows)]
    let closed = AtomicBool::new(false);
    #[cfg(windows)]
    let errors = crate::runner::platform::Drain(errors, &closed, None);
    let mut errors = errors;
    std::thread::scope(|scope| -> Result<V> {
        let diagnostics = scope.spawn(move || {
            use std::io::Read;
            let mut bytes = Vec::new();
            errors.read_to_end(&mut bytes).map(|_| bytes)
        });
        let work = scope
            .spawn(move || exchange(input, BufReader::with_capacity(65536, output), tool, args));
        while !work.is_finished() && !cancel.load(Ordering::Acquire) {
            std::thread::park_timeout(Duration::from_millis(15));
        }
        let cancelled = !work.is_finished();
        // Closing stdin normally ends stdio services. Give them time to flush.
        if !cancelled {
            let grace = Instant::now();
            while grace.elapsed() < Duration::from_millis(400) && child.try_wait()?.is_none() {
                std::thread::park_timeout(Duration::from_millis(10));
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        #[cfg(windows)]
        {
            closed.store(true, Ordering::Release);
            if !cancelled {
                crate::runner::platform::release(&guard)?;
            }
            drop(guard);
        }
        let value = work.join().map_err(|_| anyhow::anyhow!("Tool stopped"))?;
        ensure!(!cancelled, "Tool cancelled");
        let diagnostics = diagnostics
            .join()
            .map_err(|_| anyhow::anyhow!("Tool diagnostics stopped"))??;
        match value {
            Err(error) if !diagnostics.is_empty() => Err(anyhow::anyhow!(
                "{error:#}\n{}",
                String::from_utf8_lossy(&diagnostics).trim()
            )),
            other => other,
        }
    })
}

struct Pending {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<V>>,
    listing: bool,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
#[derive(Default)]
pub(super) struct Tools {
    presets: Vec<Preset>,
    expected: String,
    path: String,
    flags: String,
    selected: String,
    args: String,
    catalog: V,
    result: String,
    message: String,
    filter: String,
    page: usize,
    task: Option<Pending>,
    loaded: bool,
    reveal: bool,
}
#[derive(Clone)]
struct Preset {
    path: String,
    flags: String,
    hash: String,
}

fn saved(db: &rusqlite::Connection, change: Option<(&Preset, bool)>) -> Result<Vec<Preset>> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS presets(path TEXT NOT NULL,flags TEXT NOT NULL,hash TEXT NOT NULL,PRIMARY KEY(path,flags)) WITHOUT ROWID;")?;
    if let Some((p, remove)) = change {
        if remove {
            db.execute(
                "DELETE FROM presets WHERE path=?1 AND flags=?2 AND hash=?3",
                [&p.path, &p.flags, &p.hash],
            )?;
        } else {
            ensure!(p.hash.len() == 64, "List tools before saving a plugin");
            db.execute(
                "INSERT OR REPLACE INTO presets VALUES (?1,?2,?3)",
                [&p.path, &p.flags, &p.hash],
            )?;
        }
    }
    let mut q = db.prepare("SELECT path,flags,hash FROM presets ORDER BY path,flags")?;
    Ok(q.query_map([], |r| {
        Ok(Preset {
            path: r.get(0)?,
            flags: r.get(1)?,
            hash: r.get(2)?,
        })
    })?
    .collect::<rusqlite::Result<_>>()?)
}

fn presets(change: Option<(&Preset, bool)>) -> Result<Vec<Preset>> {
    let root = local_presets().context("No local application storage")?;
    if change.is_none() && !root.is_file() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(root.parent().context("Missing configuration folder")?)?;
    let db = rusqlite::Connection::open(root)?;
    db.busy_timeout(Duration::from_millis(30))?;
    saved(&db, change)
}

fn local_presets() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".config")
    };
    Some(crate::data_root(base).join("plugins.sqlite"))
}

pub(crate) fn saved_plugin(args: &V, folder: &Path) -> Result<V> {
    plugin_action(&presets(None)?, args, folder)
}

fn plugin_action(saved: &[Preset], args: &V, folder: &Path) -> Result<V> {
    // Launch arguments may contain secrets. Only the saved preset id crosses the room.
    let id = |p: &Preset| crate::providers::digest(&json!([p.path, p.flags, p.hash]).to_string());
    let action = field(args, "action");
    if action == "list" {
        let servers: Vec<_> = saved
            .iter()
            .map(|p| {
                let name = Path::new(&p.path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&p.path);
                json!({"id":id(p),"name":name})
            })
            .collect();
        return Ok(json!({"servers":servers}));
    }
    let p = saved
        .iter()
        .find(|p| id(p) == field(args, "server"))
        .context("Plugin changed or removed. List saved plugins again.")?;
    let (name, input) = match action {
        "tools" => ("", V::Bool(true)),
        "call" if !field(args, "tool").is_empty() => {
            (field(args, "tool"), args["arguments"].clone())
        }
        _ => anyhow::bail!("Choose tools or provide a tool name to call"),
    };
    verified_call(
        Path::new(&p.path),
        &p.flags,
        name,
        input,
        &AtomicBool::new(false),
        &p.hash,
        folder,
    )
}

fn server_path(path: &Path, folder: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    if path.components().count() > 1 {
        return Ok(folder.join(path));
    }
    let paths = std::env::var_os("PATH").unwrap_or_default();
    let extensions = std::env::var("PATHEXT").unwrap_or_default();
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(path);
        if candidate.is_file() {
            return Ok(std::path::absolute(candidate)?);
        }
        if cfg!(windows) && candidate.extension().is_none() {
            for ext in extensions.split(';').filter(|s| !s.is_empty()) {
                let file = candidate.with_extension(ext.trim_start_matches('.'));
                if file.is_file() {
                    return Ok(std::path::absolute(file)?);
                }
            }
        }
    }
    anyhow::bail!("Server not found on PATH. Choose its executable or launcher.")
}
fn verified_call(
    path: &Path,
    flags: &str,
    tool: &str,
    args: V,
    stop: &AtomicBool,
    expected: &str,
    folder: &Path,
) -> Result<V> {
    let resolved = server_path(path, folder)?;
    let path = resolved.as_path();
    use sha2::{Digest, Sha256};
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        open.share_mode(1);
    }
    let mut file = open.open(path)?;
    ensure!(file.metadata()?.is_file(), "Select the server executable");
    let mut digest = Sha256::new();
    std::io::copy(&mut file, &mut digest)?;
    let hash = format!("{:x}", digest.finalize());
    ensure!(
        (expected.is_empty() && tool.is_empty()) || hash == expected,
        "Plugin executable changed. Inspect it and trust the new file before use."
    );
    ensure!(!stop.load(Ordering::Acquire), "Cancelled");
    let mut response = call(path, flags, tool, args, stop, folder)?;
    if tool.is_empty() {
        response["executable_sha256"] = json!(hash);
    }
    Ok(response)
}
fn linework() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let path = base.join("Programs/Linework/lw.exe");
    path.is_file().then_some(path)
}
impl Tools {
    pub fn busy(&self) -> bool {
        self.task.is_some()
    }
    pub fn stop(&mut self) {
        self.task.take();
    }
    fn run(&mut self, ctx: &egui::Context, listing: bool, expand: bool, folder: &Path) {
        if self.busy() {
            return;
        }
        let tool = if listing {
            String::new()
        } else {
            self.selected.clone()
        };
        let args = if listing {
            V::Bool(expand)
        } else {
            match serde_json::from_str::<V>(if self.args.trim().is_empty() {
                "{}"
            } else {
                &self.args
            }) {
                Ok(v) if v.is_object() => v,
                _ => {
                    self.message = "Enter tool arguments as one JSON object.".into();
                    return;
                }
            }
        };
        let ctx = ctx.clone();
        let path = PathBuf::from(&self.path);
        let folder = folder.to_owned();
        let flags = self.flags.clone();
        let expected = self.expected.clone();
        if listing && !expand {
            self.catalog = V::Null;
            self.selected.clear();
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        self.task = Some(Pending {
            cancel,
            rx,
            listing,
        });
        self.message = "Running locally…".into();
        self.result.clear();
        std::thread::spawn(move || {
            let _ = tx.send(verified_call(
                &path, &flags, &tool, args, &stop, &expected, &folder,
            ));
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self) {
        let Some(task) = &self.task else { return };
        let listing = task.listing;
        match task.rx.try_recv() {
            Ok(Ok(v)) if listing => {
                self.message = format!(
                    "{} tools {}",
                    items(&v, "tools").len(),
                    if v["partial"] == true {
                        "loaded · more available"
                    } else {
                        "available"
                    }
                );
                self.page = 0;
                self.expected = field(&v, "executable_sha256").to_owned();
                self.catalog = v;
                self.selected.clear();
                self.filter.clear();
            }
            Ok(Ok(v)) => {
                self.message = if v["isError"] == true {
                    "Tool returned an error"
                } else {
                    "Result ready"
                }
                .into();
                self.reveal = true;
                let parts = items(&v, "content");
                self.result = if !parts.is_empty()
                    && v["structuredContent"].is_null()
                    && parts.iter().all(|part| {
                        part["type"] == "text"
                            && part["text"].is_string()
                            && part.as_object().is_some_and(|o| o.len() == 2)
                    }) {
                    parts
                        .iter()
                        .map(|p| field(p, "text"))
                        .collect::<Vec<_>>()
                        .join("\n")
                } else {
                    v.to_string()
                };
            }
            Ok(Err(e)) => self.message = format!("{e:#}"),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.message = "Tool session ended".into(),
        }
        self.task = None;
    }
}
impl Studio {
    pub(super) fn local_tools(&mut self, ui: &mut Ui, p: Paint) {
        let folder = match field(&self.settings, "repository") {
            "" => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            value => PathBuf::from(value),
        };
        let t = &mut self.tools;
        if !t.loaded {
            t.loaded = true;
            match presets(None) {
                Ok(values) => t.presets = values,
                Err(e) => t.message = e.to_string(),
            }
            if let Some(path) = linework() {
                t.path = path.display().to_string();
                t.flags = "serve".into();
            }
        }
        let mut draft = false;
        rooms::card(ui, p, |ui| {
            ui.label(design::title("Local tools   ·   MCP", 19.));
            ui.small(format!("Run in {}", folder.display()));
            ui.add_enabled_ui(!t.busy(), |ui| {
                let mut changed = false;
                let mut forget = None;
                let mut choice = None;
                if !t.presets.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Saved plugins");
                        for (i, s) in t.presets.iter().enumerate() {
                            ui.push_id(i, |ui| {
                                let name = Path::new(&s.path)
                                    .file_stem()
                                    .and_then(|v| v.to_str())
                                    .unwrap_or("plugin");
                                if ui
                                    .button(format!("Load {name}"))
                                    .on_hover_text(format!("{}\n{}\n{}", s.path, s.flags, s.hash))
                                    .clicked()
                                {
                                    choice = Some(s.clone());
                                }
                                if ui
                                    .button("Forget")
                                    .on_hover_text("Remove this saved launch only")
                                    .clicked()
                                {
                                    forget = Some(s.clone());
                                }
                            });
                        }
                    });
                }
                if let Some(s) = forget {
                    match presets(Some((&s, true))) {
                        Ok(values) => {
                            t.presets = values;
                            t.message = "Saved launch removed".into();
                        }
                        Err(e) => t.message = e.to_string(),
                    }
                }
                if let Some(s) = &choice {
                    t.path = s.path.clone();
                    t.flags = s.flags.clone();
                    changed = true;
                }
                design::row(ui, |ui| {
                    let cap = ui.strong("Executable");
                    changed |= design::row_field(ui, 390., TextEdit::singleline(&mut t.path))
                        .labelled_by(cap.id)
                        .changed();
                    if ui.button("Choose").clicked()
                        && let Some(path) = super::resources::choose()
                    {
                        t.path = path;
                        t.flags.clear();
                        changed = true;
                    }
                    if ui.button("Linework").clicked() {
                        if let Some(path) = linework() {
                            t.path = path.display().to_string();
                        } else {
                            t.path.clear();
                        }
                        t.flags = "serve".into();
                        changed = true;
                    }
                });
                let cap = ui.label("Launch arguments");
                changed |= ui
                    .add(
                        TextEdit::multiline(&mut t.flags)
                            .desired_rows(1)
                            .hint_text("One per line"),
                    )
                    .labelled_by(cap.id)
                    .changed();
                if changed {
                    t.expected = choice.map_or_else(String::new, |s| s.hash);
                    t.catalog = V::Null;
                    t.selected.clear();
                    t.result.clear();
                    t.args.clear();
                    t.message.clear();
                }
                if !t.expected.is_empty() && t.catalog.is_null() {
                    ui.horizontal_wrapped(|ui| {
                        ui.small(format!(
                            "Check SHA-256  {}",
                            t.expected.get(..12).unwrap_or_default()
                        ))
                        .on_hover_text(&t.expected);
                        if ui.button("Review as new").clicked() {
                            t.expected.clear();
                        }
                    });
                }
                if ui
                    .add_enabled(!t.path.is_empty(), Button::new("Trust and list tools"))
                    .clicked()
                {
                    t.run(ui.ctx(), true, false, &folder);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(p.high(), &t.message);
                if t.busy() && ui.button("Cancel tool").clicked() {
                    t.stop();
                    t.message = "Cancelled".into();
                }
            });
        });
        if t.catalog.is_null() {
            return;
        }
        rooms::card(ui, p, |ui| {
            ui.add_enabled_ui(!t.busy(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(field(&t.catalog["server"], "name"));
                    let cap = ui.label("Filter tools");
                    if ui.text_edit_singleline(&mut t.filter).labelled_by(cap.id).changed(){t.page=0;}
                    if t.catalog["partial"]==true && ui.button("Load all pages").on_hover_text("Start a fresh session and fetch this server’s remaining tools").clicked(){
                        t.run(ui.ctx(),true,true,&folder);
                    }
                    if ui.button("Save plugin").on_hover_text("Remember the executable, its SHA-256 and arguments locally. Trust is always explicit.").clicked(){
                        let item=Preset{path:t.path.clone(),flags:t.flags.clone(),hash:t.expected.clone()};
                        match presets(Some((&item,false))){Ok(v)=>{t.presets=v;t.message="Saved on this PC".into();},Err(e)=>t.message=e.to_string()}
                    }
                    if ui.button("Disconnect").clicked() {
                        *t = Tools {
                            loaded: true,
                            presets:std::mem::take(&mut t.presets),
                            ..Default::default()
                        };
                    }
                });
                let mut selected = None;
                let mut more=false;
                const PER_PAGE:usize=42;
                ui.horizontal_wrapped(|ui| {
                    for (n,item) in items(&t.catalog, "tools")
                        .iter()
                        .filter(|v| field(v, "name").contains(&t.filter))
                        .skip(t.page*PER_PAGE).take(PER_PAGE+1).enumerate()
                    {
                        if n==PER_PAGE {more=true;break}
                        let name = field(item, "name");
                        if ui
                            .add(design::toggle(name == t.selected, name))
                            .on_hover_ui(|ui|{ui.label(field(item,"description"));})
                            .clicked()
                        {
                            selected = Some(name.to_owned());
                        }
                    }
                });
                if t.page>0||more{
                    ui.horizontal_wrapped(|ui|{
                        if ui.add_enabled(t.page>0,Button::new("Previous tools")).clicked(){t.page=t.page.saturating_sub(1);}
                        ui.label(format!("Page {}",t.page+1));
                        if ui.add_enabled(more,Button::new("Next tools")).clicked(){t.page+=1;}
                    });
                }
                if let Some(name) = selected {
                    t.selected = name;
                    t.reveal = true;
                    t.result.clear();
                    let root = field(&self.settings, "repository");
                    t.args = if field(&t.catalog["server"], "name") == "linework"
                        && !root.is_empty()
                        && t.selected == "find"
                    {
                        json!({"path":root,"pattern":"TODO"}).to_string()
                    } else {
                        String::new()
                    };
                }
                if let Some(item) = items(&t.catalog, "tools")
                    .iter()
                    .find(|v| v["name"] == t.selected)
                {
                    ui.collapsing("Tool description and input schema", |ui| {
                        ui.label(field(item, "description"));
                        ui.monospace(item["inputSchema"].to_string());
                    });
                    let cap = ui.label("Tool input");
                    if t.reveal && t.result.is_empty() {
                        cap.scroll_to_me(Some(egui::Align::Center));
                        t.reveal = false;
                    }
                    ui.add(
                        TextEdit::multiline(&mut t.args)
                            .hint_text("JSON object, or leave empty for {}")
                            .code_editor()
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(cap.id);
                    if ui.button(format!("Run {} once", t.selected)).clicked() {
                        t.run(ui.ctx(), false,false,&folder);
                    }
                }
            });
            if !t.result.is_empty() {
                if t.reveal {
                    ui.scroll_to_cursor(Some(egui::Align::Center));
                    t.reveal = false;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Copy result").clicked() {
                        ui.ctx().copy_text(t.result.clone());
                    }
                    if ui
                        .add_enabled(!self.pending, Button::new("Quote in chat"))
                        .clicked()
                    {
                        draft = true;
                    }
                });
                ScrollArea::both()
                    .id_salt("mcp-result")
                    .max_height(235.)
                    .show(ui, |ui| ui.monospace(&t.result));
            }
        });
        if draft {
            self.message.push_str(&format!(
                "\nLocal tool output ({})\n{}",
                t.selected, t.result
            ));
            self.page = Page::Chat;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deferred_catalogue_is_lazy_and_cursors_are_local() -> Result<()> {
        let make = |id: u32, name: &str, token: &str| {
            format!(
                "{}\n",
                json!({"jsonrpc":"2.0","id":id,"result":{"tools":[{"name":name}],"nextCursor":token}})
            )
        };
        let one = make(2, "first", "opaque");
        let last = format!(
            "{}\n",
            json!({"jsonrpc":"2.0","id":3,"result":{"tools":[{"name":"last"}]}})
        );
        let mut out = Vec::new();
        assert_eq!(catalogue(&mut out, one.as_bytes(), false)?["partial"], true);
        assert_eq!(out.iter().filter(|&&b| b == b'\n').count(), 1);
        let mut out = Vec::new();
        let items = catalogue(&mut out, format!("{one}{last}").as_bytes(), true)?;
        assert_eq!(items["tools"][1]["name"], "last");
        assert_eq!(items["partial"], false);
        let cmd: V = serde_json::from_str(String::from_utf8(out)?.lines().nth(1).unwrap())?;
        assert_eq!(cmd["params"]["cursor"], "opaque");
        for bad in [make(3, "later", "opaque"), make(3, "first", "another")] {
            assert!(catalogue(Vec::new(), format!("{one}{bad}").as_bytes(), true).is_err());
        }
        let init = json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}}}});
        let res = json!({"jsonrpc":"2.0","id":2,"result":{"content":[]}});
        let mut out = Vec::new();
        exchange(
            &mut out,
            format!("{init}\n{res}\n").as_bytes(),
            "first",
            json!({}),
        )?;
        let wire = String::from_utf8(out)?;
        assert!(wire.contains("tools/call") && !wire.contains("tools/list"));
        Ok(())
    }
    #[test]
    fn long_tool_messages_and_paged_catalogues_are_complete() -> Result<()> {
        let data = "測試 abc".repeat(1_000_000);
        let mut encoded = Vec::new();
        for _ in 0..50 {
            send(
                &mut encoded,
                json!({"jsonrpc":"2.0","method":"notifications/progress"}),
            )?;
        }
        send(
            &mut encoded,
            json!({"jsonrpc":"2.0","id":5,"result":{"text":data}}),
        )?;
        assert!(encoded.len() > 8 * 1024 * 1024);
        let mut rx = BufReader::with_capacity(7, encoded.as_slice());
        assert_eq!(response(&mut Vec::new(), &mut rx, 5)?["text"], data);
        let mut pages = Vec::new();
        for n in 2..=43 {
            let names = (0..110)
                .map(|j| json!({"name":format!("tool{n}_{j}")}))
                .collect::<Vec<_>>();
            send(
                &mut pages,
                json!({"jsonrpc":"2.0","id":n,"result":{"tools":names,"nextCursor":(n<43).then(||n.to_string())}}),
            )?;
        }
        let all = catalogue(Vec::new(), pages.as_slice(), true)?;
        assert_eq!(items(&all, "tools").len(), 42 * 110);
        Ok(())
    }
    #[test]
    fn server_ping_and_mixed_tool_results_survive() -> Result<()> {
        let mut wire = Vec::new();
        let mixed = json!({"content":[{"type":"text","text":"summary"},{"type":"image","mimeType":"image/png","data":"iVBORw0KGgo="}],"structuredContent":{"verdict":"contradiction"}});
        send(
            &mut wire,
            json!({"jsonrpc":"2.0","id":"server-id","method":"ping"}),
        )?;
        send(&mut wire, json!({"jsonrpc":"2.0","id":2,"result":mixed}))?;
        let mut sent = Vec::new();
        let result = response(&mut sent, &mut wire.as_slice(), 2)?;
        assert_eq!(
            serde_json::from_slice::<V>(&sent)?,
            json!({"jsonrpc":"2.0","id":"server-id","result":{}})
        );
        let (tx, rx) = mpsc::channel();
        let mut state = Tools {
            task: Some(Pending {
                cancel: Arc::new(AtomicBool::new(false)),
                rx,
                listing: false,
            }),
            ..Default::default()
        };
        tx.send(Ok(result))?;
        state.poll();
        assert_eq!(serde_json::from_str::<V>(&state.result)?, mixed);
        Ok(())
    }

    #[test]
    fn reject_unrelated_rpc_response() {
        let mut wrong = &b"{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{}}\n"[..];
        assert!(response(&mut Vec::new(), &mut wrong, 2).is_err());
    }
    #[test]
    #[ignore = "Uses installed Linework"]
    fn linework_mcp_roundtrip() -> Result<()> {
        let path = linework().context("Install Linework")?;
        let cancel = AtomicBool::new(false);
        let db = rusqlite::Connection::open_in_memory()?;
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let list = verified_call(&path, "serve", "", V::Null, &cancel, "", folder)?;
        let entry = Preset {
            path: path.display().to_string(),
            flags: "serve".into(),
            hash: field(&list, "executable_sha256").into(),
        };
        ensure!(saved(&db, Some((&entry, false)))?.len() == 1);
        ensure!(
            verified_call(
                &path,
                "serve",
                "",
                V::Null,
                &cancel,
                &"0".repeat(64),
                folder
            )
            .unwrap_err()
            .to_string()
            .contains("changed")
        );
        let plugins = saved(&db, None)?;
        let query = |v| crate::protocol::arguments("room_plugin", v);
        let list_saved = plugin_action(&plugins, &query(json!({}))?, folder)?;
        let server = &list_saved["servers"][0]["id"];
        ensure!(
            server.is_string()
                && list_saved["servers"][0].get("flags").is_none()
                && list_saved["servers"][0].get("path").is_none()
        );
        let inventory = plugin_action(
            &plugins,
            &query(json!({"action":"tools","server":server}))?,
            folder,
        )?;
        ensure!(
            items(&inventory, "tools")
                .iter()
                .any(|v| v["name"] == "info")
        );
        let args = query(
            json!({"action":"call","server":server,"tool":"info","arguments":{"path":"Cargo.toml"}}),
        )?;
        let answer = plugin_action(&plugins, &args, folder)?;
        ensure!(
            answer["isError"] == false
                && field(&answer["content"][0], "text")
                    .contains(&folder.join("Cargo.toml").metadata()?.len().to_string())
        );
        ensure!(saved(&db, Some((&entry, true)))?.is_empty());
        assert!(plugin_action(&saved(&db, None)?, &args, folder).is_err());
        ensure!(
            items(&list, "tools").iter().any(|v| v["name"] == "info"),
            "Missing info"
        );
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let v = verified_call(
            &path,
            "serve",
            "info",
            json!({"path":"Cargo.toml"}),
            &cancel,
            &entry.hash,
            folder,
        )?;
        ensure!(
            v["isError"] == false
                && field(&v["content"][0], "text").contains(&file.metadata()?.len().to_string()),
            "Wrong file info {v}"
        );
        Ok(())
    }
}
