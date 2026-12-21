use super::*;
use std::time::{Duration, Instant};

// Refresh the live viewport only while it is visible. Keep one frame in flight.
const LIVE_REFRESH: Duration = Duration::from_millis(150);
const IDLE_REFRESH: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Panel {
    address: String,
    dialog: String,
    current: V,
    pixels: Option<egui::TextureHandle>,
    frame_due: Option<Instant>,
    awaiting: bool,
    typing: bool,
    pub(super) took_control: bool,
    error: String,
}

impl Panel {
    pub(super) fn receive(&mut self, mut data: V) {
        if data["action"] == "view" || data["error"].is_string() {
            self.awaiting = false;
        }
        if let Some(message) = data["error"].as_str() {
            self.error = message.to_owned();
            self.frame_due = Some(Instant::now() + IDLE_REFRESH);
            return;
        }
        if data["action"] != "view" {
            self.error.clear();
        }
        if data["running"] != true {
            self.pixels = None;
            self.typing = false;
        }
        if self.address == field(&self.current, "url") || self.address.is_empty() {
            self.address = field(&data, "url").to_owned();
        }
        if data["image"].is_string() {
            self.frame_due = Some(Instant::now() + LIVE_REFRESH);
        } else if data["action"] == "view" {
            self.frame_due = Some(Instant::now() + IDLE_REFRESH);
        } else {
            self.frame_due = None;
        }
        data["attachment"] = V::Null;
        self.current = data;
    }

    fn image(&mut self, ui: &mut Ui) -> Result<()> {
        if let V::String(raw) = self.current["image"].take() {
            let decoded = crate::workspace::room::materials::image(&B64.decode(raw)?)?.to_rgba8();
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [decoded.width() as _, decoded.height() as _],
                decoded.as_raw(),
            );
            let options = egui::TextureOptions::LINEAR;
            if let Some(texture) = &mut self.pixels {
                texture.set(image, options);
            } else {
                self.pixels = Some(ui.ctx().load_texture("shared-page", image, options));
            }
        }
        Ok(())
    }

    fn controls(&mut self, ui: &mut Ui, attach: bool, out: &mut Vec<V>) {
        let owner = field(&self.current, "owner");
        let running = self.current["running"] == true;
        ui.horizontal_wrapped(|ui| {
            if !owner.is_empty() {
                ui.strong(owner);
            }
            if owner == "user" {
                if ui.button("Release").clicked() {
                    out.push(json!({"action":"release"}));
                }
            } else if ui.button("Take control").clicked() {
                out.push(json!({"action":"claim"}));
            }
            if ui
                .add_enabled(running && attach, Button::new("Attach screenshot"))
                .clicked()
            {
                out.push(json!({"action":"screenshot"}));
            }
            if ui.button("Stop").clicked() {
                out.push(json!({"action":"stop"}));
            }
        });
        if running {
            ui.horizontal_wrapped(|ui| {
                for page in items(&self.current, "pages") {
                    let name = field(page, "title");
                    let label = if name.is_empty() {
                        field(page, "url")
                    } else {
                        name
                    };
                    let button =
                        Button::selectable(page["active"] == true, T::new(label).size(13.))
                            .truncate();
                    if ui
                        .add_sized([143., 24.], button)
                        .on_hover_text(field(page, "url"))
                        .clicked()
                    {
                        out.push(json!({"action":"select_page","page":page["id"]}));
                    }
                    if ui.small_button("×").on_hover_text("Close tab").clicked() {
                        out.push(json!({"action":"close_page","page":page["id"]}));
                    }
                }
                if ui.button("+").on_hover_text("New tab").clicked() {
                    out.push(json!({"action":"new_page"}));
                }
            });
        }
        ui.horizontal(|ui| {
            if running {
                for (label, action) in [
                    ("Back", "back"),
                    ("Forward", "forward"),
                    ("Reload", "reload"),
                ] {
                    if ui.button(label).clicked() {
                        out.push(json!({"action":action}));
                    }
                }
            }
            let address = ui.add(
                TextEdit::singleline(&mut self.address)
                    .hint_text("Web address")
                    .desired_width((ui.available_width() - 60.).max(100.)),
            );
            if (address.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                || ui.button("Go").clicked()
            {
                out.push(json!({"action":"open","url":self.address.trim()}));
            }
            if address.has_focus() {
                self.typing = false;
            }
        });
        if self.current["dialog"].is_object() {
            ui.label(field(&self.current["dialog"], "message"));
            if self.current["dialog"]["type"] == "prompt" {
                ui.text_edit_singleline(&mut self.dialog);
            }
            ui.horizontal(|ui| {
                for (name, accept) in [("OK", true), ("Cancel", false)] {
                    if ui.button(name).clicked() {
                        out.push(json!({"action":"dialog","accept":accept,"text":self.dialog}));
                        self.dialog.clear();
                    }
                }
            });
        }
    }

    fn viewport(&mut self, ui: &mut Ui, out: &mut Vec<V>) {
        let Some(texture) = &self.pixels else { return };
        let size = texture.size_vec2();
        let response = ui.add(
            egui::Image::new(texture)
                .fit_to_exact_size(size * (ui.available_width() / size.x).min(1.))
                .sense(egui::Sense::click()),
        );
        if response.clicked_elsewhere() {
            self.typing = false;
        }
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let point = (pos - response.rect.min) / response.rect.size() * size;
            out.push(json!({"action":"click","x":point.x,"y":point.y}));
            response.request_focus();
            self.typing = true;
        }
        if response.hovered() {
            let scroll = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            if scroll != 0. {
                out.push(json!({"action":"scroll","delta":-scroll}));
            }
        }
        if !self.typing || !response.has_focus() {
            return;
        }
        for event in ui.input(|i| i.events.clone()) {
            match event {
                egui::Event::Text(value) | egui::Event::Paste(value) => {
                    out.push(json!({"action":"type","text":value}))
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let special = matches!(
                        key,
                        egui::Key::Enter
                            | egui::Key::Tab
                            | egui::Key::Escape
                            | egui::Key::Backspace
                            | egui::Key::Delete
                            | egui::Key::Home
                            | egui::Key::End
                            | egui::Key::ArrowUp
                            | egui::Key::ArrowDown
                            | egui::Key::ArrowLeft
                            | egui::Key::ArrowRight
                            | egui::Key::PageUp
                            | egui::Key::PageDown
                    );
                    if special || modifiers.ctrl || modifiers.alt || modifiers.mac_cmd {
                        let mask = u8::from(modifiers.alt)
                            + 2 * u8::from(modifiers.ctrl)
                            + 4 * u8::from(modifiers.mac_cmd)
                            + 8 * u8::from(modifiers.shift);
                        out.push(json!({"action":"key","key":key.name(),"modifiers":mask}));
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, attach: bool) -> Vec<V> {
        let mut out = Vec::new();
        self.controls(ui, attach, &mut out);
        if let Err(e) = self.image(ui) {
            self.error = e.to_string();
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        if !self.current["dialog"].is_object() {
            self.viewport(ui, &mut out);
        }
        for action in &mut out {
            if matches!(
                field(action, "action"),
                "click"
                    | "scroll"
                    | "key"
                    | "type"
                    | "dialog"
                    | "screenshot"
                    | "back"
                    | "forward"
                    | "reload"
            ) {
                action["page"] = self.current["active_page"].clone();
            }
            match field(action, "action") {
                "stop" | "release" => self.took_control = false,
                "screenshot" => {}
                _ => self.took_control = true,
            }
        }
        if !self.awaiting {
            let until = self
                .frame_due
                .map(|t| t.saturating_duration_since(Instant::now()))
                .unwrap_or_default();
            if until.is_zero() || !out.is_empty() {
                out.push(json!({"action":"view"}));
                self.awaiting = true;
            } else {
                ui.ctx().request_repaint_after(until);
            }
        }
        out
    }
}
