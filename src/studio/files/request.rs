//! Asking the team to change committed files.
use super::*;
use egui::TextEdit;

impl Studio {
    /// Files picked for the request so far.
    pub(super) fn picked(&self, ui: &mut Ui, p: Paint) -> Option<Act> {
        if self.files.selection.is_empty() {
            return None;
        }
        section(ui, p, "Sharing", "with the team");
        let shown = &self.files.open["path"];
        let mut act = None;
        ui.horizontal_wrapped(|ui| {
            for f in &self.files.selection {
                let mode = if f["editable"] == true {
                    "Edit"
                } else {
                    "Read"
                };
                let name = format!("{mode}  {}", field(f, "path"));
                if ui.add(toggle(f["path"] == *shown, name)).clicked() {
                    act = Some(Act::Picked(f.clone()));
                }
            }
        });
        act
    }
    pub(super) fn request(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let single = self.files.selection.is_empty();
        let chosen = self.pick(ui, open, p);
        let label = ui.strong("Change request");
        let entry = TextEdit::multiline(&mut self.files.draft)
            .desired_rows(2)
            .margin(egui::Margin::symmetric(8, 6))
            .hint_text("What should change? Include an example of the expected result.");
        wide_field(ui, entry).labelled_by(label.id);
        let selection = &self.files.selection;
        let editable = single || selection.iter().any(|f| f["editable"] == true);
        // The first pick of this frame turns a single file into a selection.
        let settled = single == selection.is_empty();
        let checked = single || chosen;
        let request = self.files.draft.trim();
        let send = open.ready
            && Access::new(&self.settings) != Access::Read
            && checked
            && editable
            && settled
            && !request.is_empty();
        let mut act = None;
        ui.horizontal_wrapped(|ui| {
            let queue = ui.add_enabled(send, main_key(p, "Queue change"));
            if queue.clicked() {
                let mut q = json!({"action":"file_task","request":request,"root":open.root,
                    "base":open.v["base"]});
                if single {
                    for key in ["path", "blob", "source"] {
                        q[key] = open.v[key].clone();
                    }
                } else {
                    q["selection"] = json!(selection);
                }
                act = Some(Act::Send(q));
            }
            let free = checked && self.message.is_empty() && self.desk.quote.is_none();
            let chat = ui
                .add_enabled(free, Button::new("Draft in chat"))
                .on_disabled_hover_text("Finish your draft first.");
            if chat.clicked() {
                act = Some(Act::Chat);
            }
            if !editable {
                ui.colored_label(p.stages[2], "Choose a file to edit.");
            }
        });
        let bytes: usize = if single {
            field(&open.v, "source").len()
        } else {
            selection.iter().map(|f| field(f, "source").len()).sum()
        };
        let what = match selection.len() {
            0 => "this file".into(),
            1 => "1 file".into(),
            n => format!("{n} files"),
        };
        ui.small(format!(
            "Queue shares {what}  ·  {bytes} B with the team. Check for secrets first."
        ));
        act
    }
    /// Keys that put the open file in the request. Returns whether it is in.
    fn pick(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> bool {
        let selection = &mut self.files.selection;
        let at = selection.iter().position(|f| f["path"] == open.v["path"]);
        let mut emptied = false;
        ui.horizontal_wrapped(|ui| {
            let Some(i) = at else {
                for (edit, label) in [(true, "Add for editing"), (false, "Add as reference")] {
                    if ui.add_enabled(open.ready, Button::new(label)).clicked() {
                        let mut f = (*open.v).clone();
                        f["editable"] = json!(edit);
                        selection.push(f);
                    }
                }
                if !selection.is_empty() {
                    ui.colored_label(p.stages[2], "Preview only");
                }
                return;
            };
            let edit = selection[i]["editable"] == true;
            let (state, other) = if edit {
                ("Team can edit", "Make read only")
            } else {
                ("Read only", "Allow edits")
            };
            ui.colored_label(p.focus, state);
            if ui.button(other).clicked() {
                selection[i]["editable"] = json!(!edit);
            }
            if ui.button("Remove from request").clicked() {
                selection.remove(i);
                emptied = selection.is_empty();
            }
        });
        if emptied {
            self.files.open = Arc::default();
            self.files.diff.clear();
        }
        at.is_some()
    }
}
