#[path = "browser.rs"]
mod browser;
use super::design::title;
use super::*;
use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use egui::{ScrollArea, TextEdit, Ui, vec2};

#[derive(Default)]
pub(super) struct Resources {
    pub draft: V,
    pub share: bool,
    pub drawer: bool,
    pub path: String,
    pub tab: usize,
    pub url: String,
    browser: browser::Panel,
    pub mini: bool,
    pub last: Option<(i64, String)>,
    pub saved: V,
    restore: String,
    viewer: V,
    image: Option<egui::TextureHandle>,
    body: String,
    lines: Vec<usize>,
    point: String,
    pub note: String,
    current: usize,
    pub refresh: Option<i64>,
    pub devices: V,
}
/// Asks for a file in the system's own window.
#[cfg(all(windows, not(feature = "preview")))]
pub(super) fn choose() -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut buf = vec![0u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_EXPLORER,
        ..Default::default()
    };
    // SAFETY: synchronous dialog, initialized structure and live writable UTF-16 buffer.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    String::from_utf16(&buf[..buf.iter().position(|v| *v == 0)?]).ok()
}
/// Asks for a folder in the system's own window.
#[cfg(all(windows, not(feature = "preview")))]
pub(super) fn choose_folder() -> Option<String> {
    use windows::Win32::{
        System::Com::*,
        UI::Shell::{
            FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
        },
    };
    // SAFETY: every object is created, used and released on this thread, while
    // COM is open here. The path is copied before its buffer is freed.
    let ask = || unsafe {
        let window: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        window.SetOptions(window.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        window.Show(None)?;
        let path = window.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let folder = path.to_string();
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok::<_, anyhow::Error>(folder?)
    };
    // SAFETY: paired with `CoUninitialize` below when it opened COM.
    let opened = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    // Closing the window without a choice is an error too.
    let folder = ask().ok();
    if opened {
        // SAFETY: this call opened COM on this thread, and nothing of it is left.
        unsafe { CoUninitialize() }
    }
    folder
}
/// Page tests run on a desktop someone is using, so they never open one.
#[cfg(any(not(windows), feature = "preview"))]
pub(super) fn choose() -> Option<String> {
    None
}
#[cfg(any(not(windows), feature = "preview"))]
pub(super) fn choose_folder() -> Option<String> {
    None
}
impl Resources {
    pub fn dirty(&self) -> bool {
        !self.draft.is_null() || !self.note.is_empty()
    }
    pub fn clear_draft(&mut self) {
        self.draft = V::Null;
        self.share = false;
    }
    pub fn receive(&mut self, op: &str, v: V) -> Result<()> {
        match op {
            "preview" => {
                self.draft = v;
                self.share = false;
                self.path.clear();
                self.drawer = false;
            }
            "backup" | "restore" => {
                if op == "backup" {
                    self.restore = field(&v, "path").to_owned();
                }
                self.saved = v;
            }
            "devices" => self.devices = v,
            "open" => {
                let data = B64.decode(field(&v, "encoded"))?;
                self.body.clear();
                self.image = None;
                self.lines.clear();
                self.point.clear();
                self.current = 0;
                if v["kind"] == "text" {
                    self.body = String::from_utf8(data)?;
                    self.lines.push(0);
                    self.lines
                        .extend(self.body.match_indices('\n').map(|(i, _)| i + 1));
                }
                self.viewer = v;
                self.tab = 1;
                self.drawer = true;
            }
            _ => {}
        }
        Ok(())
    }
    fn preview(&mut self, ui: &mut Ui) -> Result<()> {
        if self.image.is_none() && self.viewer["kind"] == "image" {
            let bytes = B64.decode(field(&self.viewer, "encoded"))?;
            let img = crate::workspace::room::materials::image(&bytes)?;
            let img = if img.width() > 1800 || img.height() > 1800 {
                img.thumbnail(1800, 1800)
            } else {
                img
            };
            let buf = img.to_rgba8();
            let data = egui::ColorImage::from_rgba_unmultiplied(
                [buf.width() as _, buf.height() as _],
                buf.as_raw(),
            );
            self.image = Some(
                ui.ctx()
                    .load_texture("review", data, egui::TextureOptions::LINEAR),
            );
        }
        if let Some(tex) = &self.image {
            let response = ui.add(
                egui::Image::new(tex)
                    .max_size(vec2(ui.available_width(), 290.))
                    .sense(egui::Sense::click()),
            );
            if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
            {
                let f = (pos - response.rect.min) / response.rect.size();
                self.point = format!("{:.1}%, {:.1}%", 100. * f.x, 100. * f.y);
            }
            let marks = items(&self.viewer, "notes")
                .iter()
                .map(|v| field(v, "point"))
                .chain([self.point.as_str()]);
            for (i, pt) in marks.enumerate() {
                if let Some((x, y)) = pt.split_once("%, ")
                    && let (Ok(x), Ok(y)) =
                        (x.parse::<f32>(), y.trim_end_matches('%').parse::<f32>())
                {
                    let pos = response.rect.min + response.rect.size() * vec2(x, y) / 100.;
                    ui.painter()
                        .circle_filled(pos, 11., C::from_rgb(255, 191, 97));
                    ui.painter().text(
                        pos,
                        egui::Align2::CENTER_CENTER,
                        i + 1,
                        egui::FontId::monospace(12.),
                        C::BLACK,
                    );
                }
            }
            ui.small("Click the image to place a numbered pin.");
        } else if !self.lines.is_empty() {
            ScrollArea::both()
                .id_salt(("material", field(&self.viewer, "hash")))
                .max_height(236.)
                .show_rows(ui, 20., self.lines.len(), |ui, range| {
                    for i in range {
                        let s = self.line(i);
                        let text = format!("{:>4}    {}", i + 1, s);
                        if ui
                            .selectable_label(
                                i == self.current && !self.point.is_empty(),
                                T::new(text).monospace(),
                            )
                            .clicked()
                        {
                            self.current = i;
                            self.point = format!("Line {}", i + 1);
                        }
                    }
                });
            ui.small("Click a line to annotate.");
        } else {
            ui.small("Binary attachment. Save a copy to open in its own application.");
        }
        Ok(())
    }
    fn line(&self, i: usize) -> &str {
        match self.lines.get(i) {
            Some(start) => self.body
                [*start..self.lines.get(i + 1).copied().unwrap_or(self.body.len())]
                .trim_end(),
            None => "",
        }
    }
    pub fn saved_note(&mut self) {
        self.note.clear();
        self.refresh = self.viewer["post"].as_i64();
    }
    fn export(&self) -> Result<String> {
        use std::io::Write;
        let data = B64.decode(field(&self.viewer, "encoded"))?;
        let folder = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("HOME"))
            .context("Missing profile")?;
        let dir = crate::data_root(folder).join("Exports");
        std::fs::create_dir_all(&dir)?;
        let name = field(&self.viewer, "name");
        anyhow::ensure!(
            !name.is_empty() && !name.contains(['/', '\\', ':']) && !matches!(name, "." | ".."),
            "Invalid file name"
        );
        let file = dir.join(format!("{}-{name}", &crate::workspace::nonce()?[..10]));
        let mut f = std::fs::File::create_new(&file)?;
        f.write_all(&data)?;
        f.sync_all()?;
        Ok(file.display().to_string())
    }
}
impl Studio {
    pub(super) fn browser_reply(&mut self, mut data: V) {
        if data["attachment"].is_object() {
            if self.resources.draft.is_null() {
                self.resources.draft = data["attachment"].take();
                self.resources.share = false;
                self.resources.drawer = false;
                self.page = Page::Chat;
            } else {
                self.error = "The message already has an attachment.".into();
            }
        }
        self.resources.browser.receive(data);
    }

    fn shared_page(&mut self, body: V) {
        self.send(json!({"action":"browser","body":body,"room":self.board.project,"stream":self.board.stream}));
    }

    fn leave_browser(&mut self) {
        if std::mem::take(&mut self.resources.browser.took_control) {
            self.shared_page(json!({"action":"release"}));
        }
    }

    pub(super) fn resource(&mut self, op: &str, b: V) {
        self.change(json!({"action":"resource","op":op,"body":b}));
    }
    /// The keys for a file, in the row they are called from.
    pub(super) fn attachment_controls(&mut self, ui: &mut Ui, p: Paint) {
        if self.resources.draft.is_null() {
            /// Window width below which the key is a single word.
            const NARROW: f32 = 700.;
            let word = if ui.ctx().content_rect().width() < NARROW {
                "Attach"
            } else {
                "Attach file"
            };
            if ui
                .add_enabled(self.available(), Button::new(word))
                .clicked()
            {
                if let Some(path) = choose() {
                    self.resource("preview", json!({"path":path}));
                } else {
                    self.resources.tab = 0;
                    self.resources.drawer = true;
                }
            }
        } else {
            let a = &self.resources.draft;
            ui.colored_label(
                p.high(),
                format!("{}, {}", field(a, "name"), design::amount(a["size"].as_u64().unwrap_or_default())),
            );
            let can_share = a["kind"] == "text";
            ui.add_enabled_ui(!self.pending, |ui| {
                if can_share {
                    design::tick(ui, p, &mut self.resources.share, "Include text in question");
                }
                if !self.resources.share {
                    ui.small("Local only");
                }
                if ui.button("Remove file").clicked() {
                    self.resources.clear_draft();
                }
            });
        }
    }
    pub(super) fn materials(&mut self, ctx: &egui::Context, p: Paint) {
        if self.available()
            && let Some(post) = self.resources.refresh.take()
        {
            self.resource("open", json!({"post":post}));
        }
        if self.page == Page::Chat
            && self.available()
            && self.resources.draft.is_null()
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            self.resource("preview", json!({"path":path}));
        }
        if !self.resources.drawer {
            self.leave_browser();
            return;
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        // A shared page needs room; the forms read better in a narrow column.
        let width = if self.resources.tab == 3 { 920. } else { 640. };
        design::dialog(ctx, p, "Project resources", width, |ui| {
            ui.horizontal_wrapped(|ui|{
                design::pick(ui, &mut self.resources.tab,0,"Shared files");
                if !self.resources.viewer.is_null(){design::pick(ui, &mut self.resources.tab,1,"Annotate");}
                design::pick(ui, &mut self.resources.tab,3,"Shared browser");
                design::pick(ui, &mut self.resources.tab,2,"Web research");
            });
            ui.separator();
            ScrollArea::vertical().id_salt("resource-sheet").max_height(ctx.content_rect().height()*0.70).show(ui,|ui|{
                if self.resources.tab==3{
                    let attach=self.resources.draft.is_null() && self.available();
                    for body in self.resources.browser.show(ui, attach) {
                        self.shared_page(body);
                    }
                }else if self.resources.tab==2{
                    let c=design::subhead(ui, "Web address");
                    design::wide_field(ui, TextEdit::singleline(&mut self.resources.url).hint_text("https://")).labelled_by(c.id);
                    ui.horizontal_wrapped(|ui|{
                        if ui.button("Open reference").clicked(){
                            match reference(self.resources.url.trim()){
                                Ok(())=>{self.confirm.say("Opening the reference window");close=true;}
                                Err(e)=>self.error=format!("{e:#}")
                            }
                        }
                        if ui.add_enabled(!self.pending&&!self.resources.url.trim().is_empty(),Button::new("Cite in draft")).clicked(){
                            self.message.push_str(&format!("\nSource  {}\n",self.resources.url.trim()));
                            self.page=Page::Chat;
                            close=true;
                        }
                    });
                }else if self.resources.tab==0{
                    ui.label(title("Attach a file",19.));
                    design::row(ui, |ui|{
                        let label=ui.label("File path");
                        design::row_field(ui, (ui.available_width() - 290.).max(140.), TextEdit::singleline(&mut self.resources.path)).labelled_by(label.id);
                        if ui.button("Browse").clicked()&&let Some(path)=choose(){self.resources.path=path;}
                        if ui.add_enabled(self.available()&&!self.resources.path.is_empty()&&self.resources.draft.is_null(),Button::new("Add to draft")).clicked(){
                            self.page=Page::Chat;
                            self.resource("preview",json!({"path":self.resources.path.trim_matches('"')}));
                        }
                    });
                    ui.add_space(14.);
                    let rows=items(&self.settings,"materials");
                    ui.label(title("Project attachments",18.));
                    if rows.is_empty(){ui.colored_label(p.quiet,"Files sent in Chat are kept here.");}
                    let mut show=None;
                    for v in rows{
                        ui.separator();
                        ui.horizontal_wrapped(|ui|{
                            if ui.add_enabled(self.available()&&self.resources.note.is_empty(),Button::new(field(v,"name"))).clicked(){show=Some(v["post"].clone());}
                            ui.colored_label(p.quiet, attachment_facts(v));
                        });
                    }
                    if let Some(id)=show{self.resource("open",json!({"post":id}));}
                }else{
                    let r=&mut self.resources;
                    ui.label(title(field(&r.viewer,"name"),19.));
                    if let Err(e)=r.preview(ui){ui.colored_label(p.stages[2],e.to_string());}
                    let mut draft=None;
                    for (i,n) in items(&r.viewer,"notes").iter().enumerate(){
                        ui.horizontal_wrapped(|ui|{
                            ui.colored_label(p.high(),format!("{}  {}",i+1,field(n,"point")));
                            ui.label(field(n,"note"));
                            if ui.add_enabled(!self.pending,Button::new("Quote note")).clicked(){
                                draft=Some(format!("{} · {} · {}",field(&r.viewer,"name"),field(n,"point"),field(n,"note")));
                            }
                        });
                    }
                    ui.separator();
                    let caption=design::subhead(ui, "Review note");
                    ui.add_enabled(!self.pending,TextEdit::multiline(&mut r.note).desired_rows(2).desired_width(f32::INFINITY)).labelled_by(caption.id);
                    let mut save=false;
                    ui.horizontal_wrapped(|ui|{
                        ui.label(if r.point.is_empty(){"Whole file"}else{&r.point});
                        if ui.add_enabled(!self.pending&&!r.note.trim().is_empty(),Button::new("Save note")).clicked(){save=true;}
                        if r.point.starts_with("Line ")&&ui.add_enabled(!self.pending,Button::new("Quote line")).clicked(){
                            draft=Some(format!("{} · {}\n{}",field(&r.viewer,"name"),r.point,r.line(r.current)));
                        }
                        if ui.button("Save a copy").clicked(){
                            match r.export(){Ok(path)=>{ui.ctx().copy_text(path.clone());self.confirm.show(COPIED,path);},Err(e)=>self.error=e.to_string()}
                        }
                    });
                    if let Some(s)=draft{
                        if !self.message.is_empty(){self.message.push('\n');}
                        self.message.push_str(&s);self.page=Page::Chat;close=true;
                    }
                    if save{let body=json!({"post":r.viewer["post"],"hash":r.viewer["hash"],"point":r.point,"note":r.note});self.control("annotate","",body);}
                }
            });
            if !self.error.is_empty(){ui.colored_label(p.stages[2],&self.error);}
            if ui.button("Done").clicked(){close=true;}
        });
        self.resources.drawer = !close;
        if !self.resources.drawer || self.resources.tab != 3 {
            self.leave_browser();
        }
    }
    pub(super) fn backup_panel(&mut self, ui: &mut Ui, p: Paint) {
        rooms::card(ui, p, |ui| {
            ui.label(title("Back up all projects", 20.));
            ui.label("Includes room history and local project files. Linked folders and separate Git worktrees stay in place.");
            ui.small("Stop the team first. New copies appear beside the room folder.");
            ui.monospace(field(&self.settings, "room_folder"));
            let ready = self.available() && self.runtime["paused"] == true;
            if ui
                .add_enabled(ready, Button::new("Create verified backup"))
                .clicked()
            {
                self.resource("backup", V::Null);
            }
            ui.separator();
            let label = ui.strong("Backup folder");
            ui.add(TextEdit::singleline(&mut self.resources.restore).desired_width(f32::INFINITY))
                .labelled_by(label.id);
            ui.small("Use your own trusted backup. A restored room starts paused and keeps the original intact.");
            if ui
                .add_enabled(
                    ready && !self.resources.restore.is_empty(),
                    Button::new("Restore a separate copy"),
                )
                .clicked()
            {
                self.resource("restore", json!({"path":self.resources.restore}));
            }
            let result = &self.resources.saved;
            if result.is_object() {
                let restored = result["restored"] == true;
                ui.colored_label(
                    p.high(),
                    if restored {
                        "Restored room ready"
                    } else {
                        "Backup verified"
                    },
                );
                ui.monospace(field(result, "path"));
                ui.label(format!(
                    "{} projects   ·   {} B",
                    result["projects"], result["size"]
                ));
                if ui.button("Copy folder path").clicked() {
                    ui.ctx().copy_text(field(result, "path").into());
                }
                if restored && ui.button("Open restored room").clicked() {
                    let r = std::env::current_exe().and_then(|f| {
                        std::process::Command::new(f)
                            .arg("--managed-room")
                            .arg(field(result, "path"))
                            .spawn()
                    });
                    if let Err(e) = r {
                        self.error = e.to_string();
                    }
                }
            }
        });
    }
}
impl Studio {
    pub(super) fn connections(&mut self, ui: &mut Ui, p: Paint) {
        rooms::card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(title("Where your agents run", 19.));
                if ui.button("Check this PC").clicked() {
                    self.resource("devices", V::Null);
                }
                if ui.button("Open queue").clicked() {
                    self.admin.tab = 4;
                }
            });

            if let Some(devices) = self.resources.devices.as_array() {
                for d in devices {
                    let actor = field(d, "name");
                    ui.horizontal_wrapped(|ui| {
                        handoff::emblem(ui, p, &self.crew, actor, 34.);
                        ui.strong(actor);
                        if d["path"].is_string() {
                            ui.colored_label(p.high(), "Installed")
                                .on_hover_text(field(d, "path"));
                        } else {
                            ui.colored_label(p.stages[2], "Not found locally");
                        }
                    });
                }
                ui.small("Local apps only. Check recent turns under Live.");
            }
            ui.horizontal_wrapped(|ui| {
                let mut on = self.settings["alerts"] != false;
                if design::tick(ui, p, &mut on, "Flash taskbar for new reviews or stopped jobs")
                    .changed()
                {
                    self.control("notifications", "", json!({"enabled":on}));
                }
                if ui.button("Pop out live status").clicked() {
                    self.resources.mini = true;
                }
            });
        });
        rooms::card(ui, p, |ui| {
            ui.label(title("Repository access", 19.));
            ui.label("Applies to this project's file tasks. Only explicitly selected committed text can be shared. Branch creation always needs a separate approval.");
            let current = self.settings["access"]
                .as_str()
                .unwrap_or("branch")
                .to_owned();
            ui.horizontal_wrapped(|ui| {
                for (mode, label) in [
                    ("browse", "Browse only"),
                    ("review", "Propose changes"),
                    ("branch", "Allow local branches"),
                ] {
                    if ui
                        .add_enabled(
                            self.runtime["paused"] == true,
                            design::toggle(current == mode, label),
                        )
                        .clicked()
                        && current != mode
                    {
                        self.control("access", "", json!({"mode":mode}));
                    }
                }
            });
            ui.small("Pause the project before changing permissions. Existing review history stays visible.");
        });
    }
}

/// Where an attachment was sent, its size and how many notes it has.
fn attachment_facts(v: &V) -> String {
    let size = design::amount(v["size"].as_u64().unwrap_or_default());
    let mut facts = vec![format!("sent in {}", field(v, "channel")), size];
    match v["notes"].as_u64().unwrap_or_default() {
        0 => {}
        1 => facts.push("1 note".into()),
        n => facts.push(format!("{n} notes")),
    }
    facts.join(", ")
}
/// Said once a copy of a file is saved.
pub(super) const COPIED: &str = "Copy saved, path copied";
fn reference(url: &str) -> Result<()> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    anyhow::ensure!(
        crate::providers::reference_url(url),
        "Use a complete https:// web address"
    );
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--reference")
        .stdin(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .context("Missing browser handoff")?
        .write_all(url.as_bytes())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
