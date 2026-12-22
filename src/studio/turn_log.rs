//! The Activity page of History: each finished turn with what it said and
//! used, and a search through everything the project kept.
use super::{dashboard::sentence, design::*, rooms::card, *};
use egui::{TextEdit, Ui, vec2};

const FACE: f32 = 34.;
/// Lines of a reply shown before it is opened.
const GLIMPSE: usize = 3;

/// What was asked of a turn.
enum Open {
    Task(String),
    Attempt(V),
}
/// What a turn led to, as it reads after the agent's name.
fn outcome(report: &V) -> String {
    let to = match field(report, "to") {
        "" => String::new(),
        "user" => " to you".into(),
        who => format!(" to {}", sentence(who)),
    };
    match field(report, "decision") {
        "" => "took a turn".into(),
        "deliver" => format!("delivered a result{to}"),
        "handoff" | "delegate" => format!("handed work{to}"),
        "answer" => "answered".into(),
        "note" => "wrote a note".into(),
        "continue" => "made progress".into(),
        "finish" => "finished".into(),
        "block" => "got stuck".into(),
        "approve" => "approved the result".into(),
        "revise" => "asked for changes".into(),
        "panel" => "took part in a team decision".into(),
        "vote" => "voted".into(),
        other => other.into(),
    }
}
/// The model that answered, and the one asked for when it differs.
fn answered_by(reply: &V) -> String {
    let (asked, reported) = (field(reply, "model"), field(reply, "reported_model"));
    if reported.is_empty() {
        format!("{asked} (requested only)")
    } else if reported == asked {
        asked.to_owned()
    } else {
        format!("{reported} (asked for {asked})")
    }
}
/// What a turn ran on and used.
fn facts(r: &V) -> String {
    let reply = &r["reply"];
    let mut all = vec![
        answered_by(reply),
        duration(reply["ms"].as_u64().unwrap_or_default()),
        format!("{} read", amount(r["bytes"].as_u64().unwrap_or_default())),
    ];
    let tools: Vec<_> = items(reply, "tools").iter().filter_map(V::as_str).collect();
    if !tools.is_empty() {
        all.push(format!("used {}", tools.join(", ")));
    }
    for skill in items(r, "skills") {
        let (name, version) = (field(skill, "name"), field(skill, "version"));
        all.push(format!("skill {name} v{version}"));
    }
    all.join(", ")
}
/// The provider's own counts, one to a line.
fn usage(ui: &mut Ui, r: &V) {
    match r["reply"]["usage"].as_object() {
        Some(counts) => {
            for (name, count) in counts {
                ui.monospace(format!("{}: {count}", name.replace('_', " ")));
            }
        }
        None => {
            ui.label("The provider reported no counts.");
        }
    }
    if let Some(ids) = r["context_ids"].as_array().filter(|ids| !ids.is_empty()) {
        let ids: Vec<_> = ids.iter().map(V::to_string).collect();
        ui.label(format!("Pinned entries it read: {}", ids.join(", ")));
    }
}

impl Studio {
    pub(super) fn turn_log(&mut self, ui: &mut Ui, p: Paint) {
        let mut searching = false;
        card(ui, p, |ui| {
            searching = self.history_search(ui, p);
            if !searching {
                self.turn_filter(ui);
            }
        });
        if searching {
            return;
        }
        let q = self.desk.filter.trim().to_lowercase();
        let turns = items(&self.admin.value, "receipts");
        let found: Vec<_> = turns.iter().filter(|r| matches(r, &q)).collect();
        let mut open = None;
        card(ui, p, |ui| {
            if found.is_empty() {
                ui.label(if q.is_empty() {
                    "No turns recorded yet. Each finished turn is kept here with its reply and what it used."
                } else {
                    "No turn matches."
                });
            }
            for (i, r) in found.into_iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                ui.push_id(r["id"].as_i64(), |ui| {
                    open = self.turn_row(ui, r, p).or(open.take());
                });
            }
        });
        match open {
            Some(Open::Attempt(id)) => self.resource("journal", json!({"attempt":id})),
            Some(Open::Task(id)) => {
                self.select(&id);
                if self.selected == id {
                    self.page = Page::Board;
                }
            }
            None => {}
        }
    }
    fn turn_row(&self, ui: &mut Ui, r: &V, p: Paint) -> Option<Open> {
        let mut open = None;
        let who = field(r, "actor");
        let report = &r["reply"]["report"];
        ui.horizontal_top(|ui| {
            let (face, _) = ui.allocate_exact_size(vec2(FACE + 6., FACE), egui::Sense::hover());
            let look = self.crew.look(who);
            look.draw(ui.painter(), p.face, face.center(), FACE);
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(title(sentence(who), 16.));
                    ui.label(outcome(report));
                    let age = board_view::age(r["time"].as_f64().unwrap_or_default());
                    ui.colored_label(p.quiet, age);
                });
                let question = field(r, "question");
                if !question.is_empty() {
                    ui.colored_label(p.quiet, format!("Asked in Chat: {question}"));
                }
                let body = field(report, "text");
                let cut = glimpse(ui, body);
                ui.colored_label(p.quiet, facts(r));
                ui.horizontal_wrapped(|ui| {
                    let id = field(r, "task");
                    if question.is_empty()
                        && let Some(t) = self.board.all.get(id)
                        && ui.button(field(&t.data, "title")).clicked()
                    {
                        open = Some(Open::Task(id.to_owned()));
                    }
                    if r["attempt"].is_number() && ui.button("Full turn and evidence").clicked() {
                        open = Some(Open::Attempt(r["attempt"].clone()));
                    }
                });
                if cut {
                    let more = report["more"] == true;
                    let name = if more { "Reply preview" } else { "Reply" };
                    ui.collapsing(name, |ui| ui.label(body));
                }
                ui.collapsing("Provider usage", |ui| usage(ui, r));
            });
        });
        open
    }
    fn turn_filter(&mut self, ui: &mut Ui) {
        row(ui, |ui| {
            let label = ui.label("Find a turn");
            let width = (ui.available_width() - 106.).max(100.);
            let field = TextEdit::singleline(&mut self.desk.filter)
                .hint_text("Agent, model, question or result");
            row_field(ui, width, field).labelled_by(label.id);
            if !self.desk.filter.is_empty() && ui.button("All turns").clicked() {
                self.desk.filter.clear();
            }
        });
    }
    fn history_search(&mut self, ui: &mut Ui, p: Paint) -> bool {
        let mut action = None;
        let mut back = false;
        let mut recent = false;
        let mut jump = None;
        let views = [
            "Recent", "Attempts", "Tools", "Chat", "Changes", "Records", "Imported",
        ];
        ui.horizontal_wrapped(|ui| {
            for name in views {
                let on = if name == "Recent" {
                    self.desk.history.is_null()
                } else {
                    self.desk.history["source"] == name
                };
                if ui.add(toggle(on, name)).clicked() {
                    if name == "Recent" {
                        recent = true;
                    } else {
                        action = Some(json!({"source":name,"query":self.desk.filter}));
                    }
                }
            }
        });
        if recent {
            self.desk.history = V::Null;
            self.desk.detail = V::Null;
            self.desk.filter.clear();
        }
        let d = &self.desk.detail;
        if d.is_object() {
            if ui.button("Back to history").clicked() {
                back = true;
            }
            ui.heading(format!("@{}  ·  {}", field(d, "actor"), field(d, "model")));
            let r = &d["receipt"]["reply"];
            let reported = |name: &str| {
                r[name]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Unverified")
            };
            ui.horizontal_wrapped(|ui| {
                ui.strong("Requested");
                ui.label(format!("{}  {}", field(d, "model"), field(d, "effort")));
                ui.strong("Reported");
                ui.label(format!(
                    "{}  {}",
                    reported("reported_model"),
                    reported("reported_effort")
                ));
            });
            if let Some(reason) = d["error"].as_str() {
                ui.colored_label(p.stages[2], reason);
            }
            if let Some(ms) = r["ms"].as_u64() {
                ui.small(format!(
                    "{:.1} s   ·   {}",
                    ms as f64 / 1000.,
                    field(d, "task")
                ));
            }
            let mut section = |name: &str, v: &V| {
                if v.is_null() {
                    return;
                }
                ui.collapsing(name, |ui| {
                    let text = v
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| serde_json::to_string_pretty(v).unwrap_or_default());
                    if ui.button("Copy").clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    ui.monospace(text);
                });
            };
            section("Request", &d["prompt"]);
            section("Response", &r["response"]);
            section("Connected servers", &r["mcp_servers"]);
            section("Offered tools", &r["available_tools"]);
            section("Denials", &r["denials"]);
            section("Run record", &d["receipt"]);
            ui.separator();
            for e in items(d, "events") {
                ui.push_id(e["id"].as_i64(), |ui| {
                    if let Some(hint) = e["event"]["scope_warning"].as_str() {
                        ui.colored_label(p.stages[2], format!("Check delegation · {hint}"));
                    }
                    ui.collapsing(format!("#{}   {}", e["id"], field(e, "label")), |ui| {
                        ui.monospace(serde_json::to_string_pretty(&e["event"]).unwrap_or_default());
                    });
                });
            }
        } else if self.desk.history.is_object() {
            let h = &self.desk.history;
            let source = field(h, "source");
            let mut load = None;
            row(ui, |ui| {
                let field = TextEdit::singleline(&mut self.desk.filter);
                let edit = row_field(ui, 330., field.hint_text("Search project history"));
                if ui.button("Search").clicked()
                    || edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    load = Some(V::Null);
                }
                if h["before"].is_number() && ui.button("Latest").clicked() {
                    load = Some(V::Null);
                }
                if h["next"].is_number() && ui.button("Older").clicked() {
                    load = Some(h["next"].clone());
                }
            });
            if let Some(before) = load {
                action = Some(json!({"source":source,"before":before,"query":self.desk.filter}));
            }
            if items(h, "entries").is_empty() {
                ui.weak("No matches");
            }
            for row in items(h, "entries") {
                let actor = field(row, "actor");
                let key = field(row, "task");
                ui.push_id(row["id"].as_i64(), |ui| {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("@{actor}"));
                        ui.colored_label(p.quiet, field(row, "kind"));
                        if source == "Attempts" && ui.button("Inspect").clicked() {
                            action = Some(json!({"attempt":row["id"]}));
                        }
                        if self.board.all.contains_key(key) && ui.link("Task").clicked() {
                            jump = Some(key.to_string());
                        }
                    });
                    let body = field(row, "body");
                    ui.add(egui::Label::new(body).truncate());
                    ui.collapsing(format!("Record #{}", row["id"]), |ui| {
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(body.to_owned());
                        }
                        ui.label(body);
                        if !field(row, "extra").trim().is_empty() {
                            ui.monospace(field(row, "extra"));
                        }
                    });
                });
            }
        }
        if back {
            self.desk.detail = V::Null;
        }
        if let Some(key) = jump {
            self.open_task(&key, 4);
        }
        if let Some(body) = action {
            self.change(json!({"action":"resource","op":"journal","body":body}));
        }
        self.desk.history.is_object() || self.desk.detail.is_object()
    }
}
/// The first lines of a reply. Returns whether there is more of it.
fn glimpse(ui: &mut Ui, body: &str) -> bool {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let ink = ui.visuals().text_color();
    let mut job =
        egui::text::LayoutJob::simple(body.trim().into(), font, ink, ui.available_width());
    job.wrap.max_rows = GLIMPSE;
    let words = ui.painter().layout_job(job);
    let cut = words.elided;
    ui.label(words);
    cut
}
/// Whether a turn is what the owner looks for: part of its text, or its
/// number after a #.
fn matches(r: &V, q: &str) -> bool {
    if let Some(n) = q.strip_prefix('#').and_then(|n| n.parse::<i64>().ok()) {
        return r["id"] == n;
    }
    let reply = &r["reply"];
    [
        field(r, "actor"),
        field(reply, "model"),
        field(r, "question"),
        field(&reply["report"], "text"),
    ]
    .iter()
    .any(|s| s.to_lowercase().contains(q))
}
