//! Local display preferences. Routing keys and model settings stay untouched.
use super::{dashboard::sentence, design::*, *};
use anyhow::{Context, Result};
use egui::{FontId, StrokeKind, Ui, vec2};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet};
const FINISH: [(&str, u32, u32, u32); 10] = [
    ("Original", 0, 0, 0),
    ("Lagoon", 0x00ffcf, 0x62f3ce, 0x007868),
    ("Iris", 0xb25aff, 0xc09cff, 0x7036bc),
    ("Solar", 0xff8b14, 0xffb265, 0x984109),
    ("Rose", 0xff3375, 0xff88a7, 0xb61757),
    ("Cobalt", 0x337fff, 0x88baff, 0x245ac1),
    ("Lime", 0x95ff1f, 0xb6ee69, 0x416910),
    ("Orchid", 0xff4ddb, 0xff9ae0, 0xa72d8a),
    ("Glacier", 0x24dfff, 0x6fe2ff, 0x006987),
    ("Pearl", 0xf3f6ff, 0xdde4fa, 0x4f5873),
];
pub const DEFAULTS: [Look; 3] = [Look(0, 0), Look(1, 0), Look(2, 0)];
const SHELLS: [&str; 3] = ["Scout", "Lynx", "Sol"];
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Look(u8, u8);
impl Look {
    pub fn shape(self) -> u8 {
        self.0
    }
    pub fn pigment(self) -> Option<C> {
        (self.1 != 0).then(|| rgb(FINISH[self.1 as usize].1))
    }
    pub fn hue(self, light: bool) -> C {
        let ix = if self.1 == 0 { self.0 + 1 } else { self.1 } as usize;
        let f = FINISH[ix];
        rgb(if light { f.3 } else { f.2 })
    }
    pub fn draw(self, g: &egui::Painter, tex: Option<Tiles>, at: egui::Pos2, size: f32) {
        if let Some(sheet) = tex {
            sheet.draw(g, at, size, self);
        }
    }
    pub(super) fn initial(key: &str) -> Self {
        if let Some(s) = DEFAULTS.get(id(key)) {
            return *s;
        }
        let h = key.bytes().fold(2166136261u32, |v, b| {
            (v ^ u32::from(b)).wrapping_mul(16777619)
        });
        Self((h % 3) as u8, 4 + ((h >> 9) % 6) as u8)
    }
}
#[derive(Default)]
pub struct Crew {
    saved: BTreeMap<String, Look>,
    db: Option<Connection>,
    pub selected: String,
    pending: Option<Look>,
    query: String,
    saved_notice: bool,
}
impl Crew {
    fn attach(&mut self, db: Connection) -> Result<()> {
        db.busy_timeout(std::time::Duration::from_millis(75))?;
        db.execute_batch("PRAGMA trusted_schema=OFF; CREATE TABLE IF NOT EXISTS portraits(handle TEXT PRIMARY KEY,shape INTEGER NOT NULL,finish INTEGER NOT NULL) WITHOUT ROWID; CREATE TABLE IF NOT EXISTS preferences(name TEXT PRIMARY KEY,value INTEGER NOT NULL) WITHOUT ROWID;")?;
        {
            let mut stmt=db.prepare("SELECT handle,shape,finish FROM portraits WHERE shape BETWEEN 0 AND 2 AND finish BETWEEN 0 AND 9 AND length(handle)<=256")?;
            for row in stmt.query_map([], |r| Ok((r.get(0)?, Look(r.get(1)?, r.get(2)?))))? {
                let (k, v) = row?;
                self.saved.insert(k, v);
            }
        }
        self.db = Some(db);
        Ok(())
    }
    fn appearance(&self) -> Result<Appearance> {
        let db = self.db.as_ref().context("Display store unavailable")?;
        let code: Option<i64> = db
            .query_row(
                "SELECT value FROM preferences WHERE name='appearance'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(code.map(Appearance::from_code).unwrap_or_default())
    }
    pub fn save_appearance(&self, look: Appearance) -> Result<()> {
        let db = self.db.as_ref().context("Display store unavailable")?;
        db.execute("INSERT INTO preferences VALUES('appearance',?1) ON CONFLICT(name) DO UPDATE SET value=excluded.value", [look.code()])?;
        Ok(())
    }
    /// Opens the store and returns how the app was last drawn.
    pub fn load(&mut self) -> Result<Appearance> {
        let path = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("XDG_DATA_HOME"))
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|s| std::path::PathBuf::from(s).join(".local/share"))
            })
            .context("No local data directory")?;
        let path = crate::data_root(path);
        std::fs::create_dir_all(&path)?;
        use rusqlite::OpenFlags as F;
        let db = Connection::open_with_flags(
            path.join("portraits.sqlite"),
            F::SQLITE_OPEN_CREATE
                | F::SQLITE_OPEN_READ_WRITE
                | F::SQLITE_OPEN_NOFOLLOW
                | F::SQLITE_OPEN_NO_MUTEX,
        )?;
        self.attach(db)?;
        self.appearance()
    }
    pub fn look(&self, k: &str) -> Look {
        self.saved
            .get(k)
            .copied()
            .unwrap_or_else(|| Look::initial(k))
    }
    fn save(&mut self, name: &str, look: Look, preview: bool) -> Result<()> {
        anyhow::ensure!(
            !name.is_empty() && name.chars().count() <= 256 && look.0 < 3 && look.1 < 10,
            "Invalid portrait"
        );
        if !preview {
            let db = self.db.as_ref().context("Portrait store unavailable")?;
            db.execute("INSERT INTO portraits VALUES(?1,?2,?3) ON CONFLICT(handle) DO UPDATE SET shape=excluded.shape,finish=excluded.finish",
                params![name,look.0,look.1])?;
        }
        self.saved.insert(name.into(), look);
        self.pending = None;
        self.saved_notice = true;
        Ok(())
    }
}
impl Studio {
    fn roster(&self) -> Vec<String> {
        let mut agents = BTreeSet::new();
        if let Some(roster) = self.runtime["agents"].as_object() {
            agents.extend(
                roster
                    .iter()
                    .filter(|(_, v)| v["archived"] != true)
                    .map(|(k, _)| k.as_str()),
            );
        }
        agents.extend(self.live.people.keys().map(String::as_str));
        for card in self.board.all.values() {
            for who in [card.owner(), field(&card.data, "recipient")] {
                if !matches!(who, "" | "user" | "team") {
                    agents.insert(who);
                }
            }
        }
        let mut rows: Vec<_> = if self.hosted {
            vec![]
        } else {
            IDS.iter().map(|k| k.to_string()).collect()
        };
        for key in agents {
            if !self.hosted && IDS.contains(&key) {
                continue;
            }
            rows.push(key.to_owned());
        }
        rows
    }
    fn choose_crew(&mut self, k: &str) {
        self.crew.selected = k.to_owned();
        self.crew.pending = None;
        self.crew.saved_notice = false;
    }
    pub(super) fn crew_page(&mut self, ui: &mut Ui, p: Paint) {
        let agents = self.roster();
        if !agents.contains(&self.crew.selected)
            && let Some(k) = agents.first()
        {
            self.choose_crew(k);
        }
        let name = self.crew.selected.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label(title(if self.native { "Team" } else { "Crew" }, 26.));
            if self.native && ui.button("Models & roles").clicked() {
                self.page = Page::Rooms;
                self.admin.tab = 2;
                self.send(json!({"action":"management"}));
            }
            ui.colored_label(p.quiet, format!("{} identities", agents.len()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.crew.query)
                        .hint_text("Find a teammate")
                        .desired_width(203.),
                );
            });
        });
        ui.add_space(8.);
        if agents.is_empty() {
            ui.label("Room members will appear when connected.");
            return;
        }
        let q = self.crew.query.trim().to_lowercase();
        let wide = ui.available_width() >= 859.;
        let draw = |app: &mut Self, ui: &mut Ui| {
            for k in &agents {
                if !q.is_empty() && !k.to_lowercase().contains(&q) {
                    continue;
                }
                let b = block(ui, 65.);
                if !ui.is_rect_visible(b) {
                    continue;
                }
                let res = hit(ui, b, &format!("Customize {k}"), ("member", k));
                let g = ui.painter();
                let look = app.crew.look(k);
                let c = look.hue(p.light);
                let active = *k == name;
                g.rect(
                    b,
                    11.,
                    if active {
                        alpha(c, 25)
                    } else if res.hovered() {
                        p.layer()
                    } else {
                        p.surface()
                    },
                    (1., if active { alpha(c, 123) } else { p.line }),
                    StrokeKind::Inside,
                );
                let at = b.left_center() + vec2(33., 0.);
                look.draw(g, p.face, at, 43.);
                let role = if app.hosted {
                    field(&app.runtime["agents"][k], "state")
                } else if IDS.contains(&k.as_str()) {
                    MODELS[id(k)]
                } else {
                    "Task owner"
                };
                text_rect(
                    g,
                    rect(at.x + 33., at.y - 22., b.width() - 93., 23.),
                    &sentence(k),
                    bold(16.),
                    p.ink,
                    1,
                );
                text_rect(
                    g,
                    rect(at.x + 33., at.y + 2., b.width() - 93., 20.),
                    if role.is_empty() { "Room member" } else { role },
                    FontId::proportional(13.),
                    p.quiet,
                    1,
                );
                icon(
                    g,
                    b.right_center() - vec2(18., 0.),
                    if active { "Review" } else { ">" },
                    c,
                    15.,
                );
                if res.clicked() {
                    app.choose_crew(k);
                }
            }
        };
        if wide {
            egui::SidePanel::left("members")
                .resizable(false)
                .exact_width((ui.available_width() * 0.27).clamp(220., 307.))
                .frame(Frame::NONE.inner_margin(Margin {
                    right: 15,
                    ..Default::default()
                }))
                .show_inside(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("members")
                        .show(ui, |ui| draw(self, ui));
                });
        } else {
            egui::ComboBox::from_id_salt("identity")
                .selected_text(&name)
                .width(230.)
                .show_ui(ui, |ui| {
                    for k in &agents {
                        if (q.is_empty() || k.to_lowercase().contains(&q))
                            && ui.selectable_label(k == &name, k).clicked()
                        {
                            self.choose_crew(k);
                        }
                    }
                });
        }
        egui::ScrollArea::vertical()
            .id_salt("portrait")
            .auto_shrink([false, false])
            .show(ui, |ui| self.studio_portrait(ui, p));
    }
    fn studio_portrait(&mut self, ui: &mut Ui, p: Paint) {
        let k = self.crew.selected.clone();
        let saved = self.crew.look(&k);
        let mut look = self.crew.pending.unwrap_or(saved);
        let c = look.hue(false);
        let r = block(
            ui,
            if ui.available_width() > 640. {
                246.
            } else {
                202.
            },
        );
        let g = ui.painter().with_clip_rect(r);
        g.rect(
            r,
            17.,
            rgb(0x19192e),
            (1., alpha(c, 70)),
            StrokeKind::Inside,
        );
        let x = r.left() + 25.;
        let y = r.top();
        let pivot = r.left_center() + vec2(r.width() * 0.715, 0.);
        let size = (r.height() * 0.87).min(r.width() * 0.39);
        let phase = if self.reduced { 0. } else { self.clock as f32 };
        let time = phase * 0.17;
        glow(&g, pivot, size * 0.84, c, 122);
        for i in 0..4 {
            let radius = size * (0.54 + i as f32 * 0.105);
            g.circle_stroke(pivot, radius, (1., alpha(c, 78 - i * 16)));
            for j in 0..7 {
                let d = vec2(
                    (time + i as f32 * 0.73 + j as f32 * 0.898).cos(),
                    (time + i as f32 * 0.73 + j as f32 * 0.898).sin(),
                );
                g.circle_filled(
                    pivot + d * radius,
                    if j == 2 { 2.7 } else { 1.1 },
                    alpha(c, if j == 2 { 245 } else { 103 }),
                );
            }
        }
        let tick = (phase * 24.) as usize % 96;
        look.draw(&g, self.cast.frame(tick), pivot, size);
        if !self.reduced && !self.preview && ui.is_rect_visible(r) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(40));
        }
        let w = r.width() * 0.46 - 32.;
        label(&g, x, y + 34., "AGENT IDENTITY", bold(12.), c);
        text_rect(
            &g,
            rect(x, y + 48., w, 51.),
            &sentence(&k),
            bold(31.),
            C::WHITE,
            1,
        );
        text_rect(
            &g,
            rect(x, y + 99., w, 27.),
            &format!(
                "{}    /    {}",
                SHELLS[look.0 as usize], FINISH[look.1 as usize].0
            ),
            bold(15.),
            rgb(0xd1cfe4),
            1,
        );
        let workload = self
            .board
            .all
            .values()
            .filter(|card| card.owner() == k && card.lane != 4)
            .count();
        let who = if !self.hosted && IDS.contains(&k.as_str()) {
            crate::providers::model(&k).unwrap_or("").to_owned()
        } else {
            format!("{workload} open assignments")
        };
        text_rect(
            &g,
            rect(x, r.bottom() - 50., w, 26.),
            &who,
            FontId::proportional(14.),
            rgb(0xbbb9d5),
            1,
        );
        ui.add_space(10.);
        ui.label(title("Silhouette", 17.));
        let row = block(ui, 79.);
        let span = (row.width() + 10.) / 3.;
        for (i, shape) in SHELLS.iter().enumerate() {
            let b = rect(
                row.left() + span * i as f32,
                row.top(),
                span - 10.,
                row.height(),
            );
            let alt = Look(i as u8, look.1);
            let selected = alt == look;
            let res = hit(ui, b, shape, ("shape", i));
            let g = ui.painter();
            let color = alt.hue(p.light);
            g.rect(
                b,
                12.,
                if selected {
                    alpha(color, 27)
                } else {
                    p.surface()
                },
                (
                    if selected { 1.6 } else { 1. },
                    if selected || res.hovered() {
                        color
                    } else {
                        p.line
                    },
                ),
                StrokeKind::Inside,
            );
            alt.draw(g, self.cast.frame(0), b.left_center() + vec2(41., 0.), 57.);
            label(
                g,
                b.left() + 80.,
                b.center().y,
                shape,
                bold(15.),
                if selected { color } else { p.ink },
            );
            if res.clicked() {
                look = alt;
            }
        }
        ui.add_space(7.);
        ui.horizontal_wrapped(|ui| {
            ui.label(title("Finish", 17.));
            ui.colored_label(
                p.quiet,
                format!("Current finish  {}", FINISH[saved.1 as usize].0),
            );
            if self.crew.saved_notice {
                ui.colored_label(p.high(), "Style saved");
            }
        });
        let n = if ui.available_width() >= 585. { 10 } else { 5 };
        for (line, group) in FINISH.chunks(n).enumerate() {
            let row = block(ui, 54.);
            let w = (row.width() / n as f32).min(92.);
            for (col, (name, _, hue, _)) in group.iter().enumerate() {
                let i = n * line + col;
                let b = rect(row.left() + w * col as f32, row.top(), w - 4., row.height());
                let res = hit(ui, b, name, ("paint", i));
                let g = ui.painter();
                let at = b.center() - vec2(0., 8.);
                let selected = look.1 as usize == i;
                let hue = if i == 0 {
                    Look(look.0, 0).hue(false)
                } else {
                    rgb(*hue)
                };
                if selected || res.hovered() {
                    g.circle_stroke(at, 17., (1.8, if p.light { p.ink } else { hue }));
                }
                g.circle_filled(at, 13., hue);
                if selected {
                    icon(g, at, "Review", rgb(0x1c2130), 17.);
                }
                center(
                    g,
                    at.x,
                    b.bottom() - 5.,
                    name,
                    FontId::proportional(12.),
                    if selected { p.ink } else { p.quiet },
                );
                if res.clicked() {
                    look.1 = i as u8;
                }
            }
        }
        ui.add_space(9.);
        if look != self.crew.pending.unwrap_or(saved) {
            self.crew.saved_notice = false;
            self.crew.pending = Some(look);
        }
        let row = block(ui, 39.);
        if action(
            ui,
            rect(row.left(), row.top(), 145., 37.),
            "Apply style",
            "Review",
            p,
            true,
        ) && let Err(e) = self.crew.save(&k, look, self.preview)
        {
            self.error = e.to_string();
        }
        if action(
            ui,
            rect(row.left() + 155., row.top(), 88., 37.),
            "Reset",
            "",
            p,
            false,
        ) {
            self.crew.pending = Some(Look::initial(&k));
            self.crew.saved_notice = false;
        }
        if self.crew.pending.is_some() {
            label(
                ui.painter(),
                row.left() + 259.,
                row.center().y,
                "Preview",
                bold(14.),
                p.quiet,
            );
        }
        ui.add_space(5.);
        ui.colored_label(
            p.quiet,
            "Your local display only. The agent’s handle, model and permissions stay the same.",
        );
        ui.add_space(9.);
        let run = self.latest.clone();
        let turns = items(&run, "turns");
        let hits: Vec<_> = turns
            .iter()
            .enumerate()
            .filter(|(_, v)| v["actor"] == k)
            .collect();
        if !hits.is_empty() {
            ui.label(title("Contributions to the latest run", 17.));
            for (i, t) in hits {
                let b = block(ui, 46.);
                let g = ui.painter();
                panel(g, b, p);
                let res = hit(
                    ui,
                    b,
                    &format!("Inspect contribution {}", i + 1),
                    ("contribution", i),
                );
                label(
                    g,
                    b.left() + 16.,
                    b.center().y,
                    format!("Turn {}    /    {}", i + 1, dashboard::action_name(t)),
                    bold(14.),
                    p.ink,
                );
                right(
                    g,
                    b.right() - 19.,
                    b.center().y,
                    format!("{}    Open", duration(t["ms"].as_u64().unwrap_or(0))),
                    bold(13.),
                    look.hue(p.light),
                );
                if res.clicked() {
                    self.page = Page::Live;
                    self.turn = Some(i);
                    self.replay = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_identities_survive_restart() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("portraits.sqlite");
        let mut crew = Crew::default();
        crew.attach(Connection::open(&path)?)?;
        crew.save("auditor", Look(1, 4), false)?;
        crew.save("opus", Look(2, 8), false)?;
        assert!(crew.save("opus", Look(3, 99), false).is_err());
        drop(crew);
        let mut next = Crew::default();
        next.attach(Connection::open(&path)?)?;
        assert_eq!(next.look("auditor"), Look(1, 4));
        assert_eq!(next.look("opus"), Look(2, 8));
        assert_eq!(next.look("claude"), Look(2, 0));
        assert_eq!(crate::providers::model("opus")?, "claude-opus-5-5");
        Ok(())
    }
}
