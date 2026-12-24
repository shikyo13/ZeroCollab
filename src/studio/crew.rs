//! Local display preferences. Routing keys and model settings stay untouched.
use super::{dashboard::sentence, design::*, *};
use anyhow::{Context, Result};
use egui::Ui;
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
pub const SHELLS: [&str; 3] = ["Scout", "Lynx", "Sol"];
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Look(u8, u8);
impl Look {
    pub fn shape(self) -> u8 {
        self.0
    }
    /// The same finish on another robot.
    pub fn on(self, shell: usize) -> Self {
        Self(shell as u8, self.1)
    }
    /// The same robot in every finish, by name.
    pub fn finishes(self) -> impl Iterator<Item = (&'static str, Self)> {
        FINISH
            .iter()
            .enumerate()
            .map(move |(i, f)| (f.0, Self(self.0, i as u8)))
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
    /// A look as rooms and presets keep it, unless this version has no such one.
    pub fn read(kept: &V) -> Option<Self> {
        let number = |i: usize| kept[i].as_u64().and_then(|n| u8::try_from(n).ok());
        Some(Self(number(0)?, number(1)?)).filter(|look| look.known())
    }
    pub fn kept(self) -> V {
        json!([self.0, self.1])
    }
    fn known(self) -> bool {
        usize::from(self.0) < SHELLS.len() && usize::from(self.1) < FINISH.len()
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
    /// Looks for every project that keeps none of its own for that name.
    saved: BTreeMap<String, Look>,
    /// Looks the open project keeps. They came with a team preset.
    own: BTreeMap<String, Look>,
    db: Option<Connection>,
    /// The agent whose card is turned over.
    pub selected: String,
    pub(super) query: String,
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
    fn preference(&self, name: &str) -> Result<Option<i64>> {
        let db = self.db.as_ref().context("Display store unavailable")?;
        let read = "SELECT value FROM preferences WHERE name=?1";
        Ok(db.query_row(read, [name], |r| r.get(0)).optional()?)
    }
    fn save_preference(&self, name: &str, value: i64) -> Result<()> {
        let db = self.db.as_ref().context("Display store unavailable")?;
        db.execute("INSERT INTO preferences VALUES(?1,?2) ON CONFLICT(name) DO UPDATE SET value=excluded.value", params![name, value])?;
        Ok(())
    }
    fn appearance(&self) -> Result<Appearance> {
        let code = self.preference("appearance")?;
        Ok(code.map(Appearance::from_code).unwrap_or_default())
    }
    pub fn save_appearance(&self, look: Appearance) -> Result<()> {
        self.save_preference("appearance", look.code())
    }
    /// Whether the app may move, when that was chosen here.
    pub fn motion(&self) -> Result<Option<bool>> {
        Ok(self.preference("motion")?.map(|on| on != 0))
    }
    pub fn save_motion(&self, on: bool) -> Result<()> {
        self.save_preference("motion", i64::from(on))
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
    /// How someone looks in the open project.
    pub fn look(&self, who: &str) -> Look {
        self.own
            .get(who)
            .copied()
            .unwrap_or_else(|| self.shared(who))
    }
    /// How someone looks in a preset or project that keeps `looks`.
    pub fn look_in(&self, looks: &V, who: &str) -> Look {
        Look::read(&looks[who]).unwrap_or_else(|| self.shared(who))
    }
    fn shared(&self, who: &str) -> Look {
        self.saved
            .get(who)
            .copied()
            .unwrap_or_else(|| Look::initial(who))
    }
    /// Takes over the looks the open project keeps.
    pub(super) fn follow(&mut self, looks: &V) {
        let looks = looks.as_object().into_iter().flatten();
        self.own = looks
            .filter_map(|(who, look)| Some((who.clone(), Look::read(look)?)))
            .collect();
    }
    pub(super) fn save(&mut self, name: &str, look: Look, preview: bool) -> Result<()> {
        anyhow::ensure!(
            !name.is_empty() && name.chars().count() <= 256 && look.known(),
            "Invalid portrait"
        );
        if !preview {
            let db = self.db.as_ref().context("Portrait store unavailable")?;
            db.execute("INSERT INTO portraits VALUES(?1,?2,?3) ON CONFLICT(handle) DO UPDATE SET shape=excluded.shape,finish=excluded.finish",
                params![name,look.0,look.1])?;
        }
        self.saved.insert(name.into(), look);
        Ok(())
    }
}
impl Studio {
    /// Gives a teammate another look: in this project alone when it keeps its
    /// own for them, and otherwise in every project that does not.
    pub(super) fn dress(&mut self, name: &str, look: Look) {
        if self.crew.own.contains_key(name) {
            self.control("look", name, json!({"look":look.kept()}));
        } else if let Err(e) = self.crew.save(name, look, self.preview) {
            self.error = e.to_string();
        }
    }
    pub(super) fn roster(&self) -> Vec<String> {
        let mut agents = BTreeSet::new();
        if let Some(roster) = self.runtime["agents"].as_object() {
            agents.extend(
                roster
                    .iter()
                    .filter(|(_, v)| v["archived"] != true)
                    .map(|(k, _)| k.as_str()),
            );
            // This computer's room knows its whole team. Names on old cards
            // and turns may belong to someone who left it.
            if self.native {
                return agents.into_iter().map(str::to_owned).collect();
            }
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
    /// Turns of the latest run in the workspace, of one agent when its card is
    /// open.
    pub(super) fn contributions(&mut self, ui: &mut Ui, p: Paint) {
        let who = self.crew.selected.clone();
        let run = self.latest.clone();
        let hits: Vec<_> = items(&run, "turns")
            .iter()
            .enumerate()
            .filter(|(_, v)| who.is_empty() || v["actor"] == who)
            .collect();
        if hits.is_empty() {
            return;
        }
        ui.add_space(9.);
        ui.label(title("Contributions to the latest run", 17.));
        for (i, t) in hits {
            let b = block(ui, 46.);
            let g = ui.painter();
            panel(g, b, p);
            let name = format!("Inspect contribution {}", i + 1);
            let res = hit(ui, b, &name, ("contribution", i));
            let actor = field(t, "actor");
            let step = format!(
                "Turn {}    {}    {}",
                i + 1,
                sentence(actor),
                dashboard::action_name(t)
            );
            label(g, b.left() + 16., b.center().y, step, bold(14.), p.ink);
            let spent = format!("{}    Open", duration(t["ms"].as_u64().unwrap_or(0)));
            let hue = self.crew.look(actor).hue(p.light);
            right(g, b.right() - 19., b.center().y, spent, bold(13.), hue);
            if res.clicked() {
                self.page = Page::Live;
                self.turn = Some(i);
                self.replay = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_project_with_its_own_looks_leaves_the_others_alone() -> Result<()> {
        let mut crew = Crew::default();
        crew.attach(Connection::open_in_memory()?)?;
        crew.save("opus", Look(2, 8), false)?;
        let looks = json!({"opus":[1,4],"auditor":[9,9],"codex":"red"});
        assert_eq!(crew.look_in(&looks, "opus"), Look(1, 4));
        assert_eq!(crew.look("opus"), Look(2, 8));
        crew.follow(&looks);
        assert_eq!(crew.look("opus"), Look(1, 4));
        // A look this version does not know is not shown.
        assert_eq!(crew.look("auditor"), Look::initial("auditor"));
        assert_eq!(crew.look("codex"), Look(0, 0));
        // The next project keeps none, and has what was chosen before.
        crew.follow(&V::Null);
        assert_eq!(crew.look("opus"), Look(2, 8));
        assert_eq!(Look::read(&Look(1, 4).kept()), Some(Look(1, 4)));
        Ok(())
    }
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
