//! The owner's decision on a change, at the foot of the open review.
use super::*;
use egui::TextEdit;

impl Studio {
    pub(super) fn verdict(&mut self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        if !open.branch.is_empty() {
            ui.colored_label(p.stages[4], "Local branch created");
            ui.monospace(&open.branch);
            return None;
        }
        if !open.current {
            let note = "The review changed. Reopen this task to see the current revision.";
            ui.colored_label(p.stages[2], note);
            return None;
        }
        if open.accepted {
            return self.save_branch(ui, open, p);
        }
        let seen = self.files.can_approve();
        if !seen {
            let note = "Open each changed file before approving the whole request.";
            ui.colored_label(p.stages[2], note);
        }
        let label = ui.strong("Review note");
        let entry = TextEdit::singleline(&mut self.files.note)
            .hint_text("What did you verify or what needs to change?");
        wide_field(ui, entry).labelled_by(label.id);
        let note = self.files.note.trim();
        let free = open.ready && !note.is_empty();
        let send = |action: &str| {
            Act::Send(
                json!({"action":action,"task_id":open.task,"update":note,"digest":open.v["submitted"],
                "reviewer":"user","file_hash":open.v["fingerprint"]}),
            )
        };
        ui.horizontal_wrapped(|ui| {
            let approve = ui
                .add_enabled(free && seen, main_key(p, "Approve change"))
                .on_disabled_hover_text(
                    "Write a review note first. Approval leaves Git untouched.",
                );
            let back = ui.add_enabled(free, Button::new("Send back for changes"));
            if approve.clicked() {
                Some(send("approve"))
            } else if back.clicked() {
                Some(send("revise"))
            } else {
                None
            }
        })
        .inner
    }
    /// An approved change becomes a branch of its own.
    fn save_branch(&self, ui: &mut Ui, open: &Open, p: Paint) -> Option<Act> {
        let name = format!("zerocollab/{}", open.task);
        ui.label("Approved. Creates one local commit on a new branch. No checkout, merge or push.");
        ui.horizontal_wrapped(|ui| {
            ui.label(T::new(&name).monospace().color(p.focus));
            if ui.button("Copy name").clicked() {
                ui.ctx().copy_text(name.clone());
            }
        });
        let free = open.ready
            && open.v["root"] == open.root
            && Access::new(&self.settings) == Access::Edit;
        let create = ui
            .add_enabled(free, main_key(p, "Create local branch"))
            .on_disabled_hover_text(
                "Link the original checkout and allow local branches in Connections",
            );
        create.clicked().then(|| {
            Act::Send(
                json!({"action":"publish_file","root":open.root,"task_id":open.task,
                "file_hash":open.v["fingerprint"]}),
            )
        })
    }
}
