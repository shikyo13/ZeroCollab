//! Project selection changes the visible board, leaving each queue with
//! its own database, provider sessions, file checks and polling schedule.
use super::*;
use std::time::Instant;

pub(super) struct Workers {
    pub(super) worker: Option<Link>,
    pub(super) local: Option<LocalTeam>,
    pub(super) browser: browser::Desk,
    pub(super) checking: Option<checks::Pending>,
    pub(super) lab: Option<super::super::team::Run>,
    pub(super) status: String,
    pub(super) next_check: Instant,
}

impl Default for Workers {
    fn default() -> Self {
        Self {
            worker: None,
            local: None,
            browser: browser::Desk::default(),
            checking: None,
            lab: None,
            status: "Disconnected".into(),
            next_check: Instant::now(),
        }
    }
}

impl Workers {
    fn connected(&self) -> bool {
        self.local.is_some()
            || self.worker.is_some()
            || self.browser.open()
            || self.checking.is_some()
            || self.lab.is_some()
    }

    fn busy(&self, data: &Workspace) -> Result<bool> {
        if self.checking.is_some() || self.lab.is_some() {
            return Ok(true);
        }
        if self.local.is_none() && self.worker.is_none() {
            return Ok(false);
        }
        Ok(data
            .db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE state IN ('running','queued'))",
            )?
            .query_row([], |r| r.get(0))?)
    }

    pub(super) fn idle(&self) -> bool {
        self.lab.is_none()
            && self.checking.is_none()
            && self.local.as_ref().is_none_or(|t| t.active.is_empty())
            && self.worker.as_ref().is_none_or(|link| link.key.is_empty())
    }

    /// Whether the team is connected, and what it says about itself.
    pub(super) fn link(&self) -> V {
        self.worker
            .as_ref()
            .map(Link::receipt)
            .or_else(|| self.local.as_ref().map(LocalTeam::receipt))
            .unwrap_or_else(|| json!({"status":self.status}))
    }

    fn wait(&self) -> Duration {
        if self.browser.pending() {
            return browser::POLL;
        }
        if self.lab.is_some() || self.checking.is_some() {
            Duration::from_millis(120)
        } else if let Some(team) = &self.local {
            team.next_poll
                .min(self.next_check)
                .saturating_duration_since(std::time::Instant::now())
        } else if let Some(link) = &self.worker {
            link.next_poll
                .saturating_duration_since(std::time::Instant::now())
                .max(Duration::from_millis(120))
        } else {
            self.next_check
                .saturating_duration_since(std::time::Instant::now())
        }
    }

    fn tick(&mut self, room: &mut Room, publish: &impl Fn(V) -> Result<()>) -> Result<bool> {
        let mut refresh = false;
        if let Err(error) = self.browser.tick(&mut room.data.db, &room.stream, publish) {
            publish(json!({"type":"room_error","text":format!("{error:#}")}))?;
        }
        if self.checking.as_ref().is_some_and(checks::Pending::ready)
            && let Some(job) = self.checking.take()
        {
            let message = match job.finish(room) {
                Ok(data) => json!({"type":"files","data":data,"stream":room.stream}),
                Err(e) => json!({"type":"refused","text":format!("{e:#}")}),
            };
            publish(message)?;
        }
        if let Some(run) = self.lab.as_mut()
            && run.tick(&room.data, publish)?
        {
            self.lab = None;
            refresh = true;
        }
        if self.lab.is_none() && self.next_check <= std::time::Instant::now() {
            refresh |= scheduler::checkin(&mut room.data.db)?;
            self.next_check = std::time::Instant::now() + Duration::from_secs(30);
        }
        if let Some(team) = self.local.as_mut() {
            let before = (team.used, team.active.len(), room.data.db.total_changes());
            match team.tick(room) {
                Ok(true) => {
                    room.data.db.execute("DELETE FROM local_queue", [])?;
                    self.status = format!("Local queue finished • {} turns", team.used);
                    self.local = None;
                    refresh = true;
                }
                Ok(false) => {
                    refresh |=
                        before != (team.used, team.active.len(), room.data.db.total_changes())
                }
                Err(e) => {
                    let detail = format!("Local queue retrying. {e:#}");
                    if self.status != detail {
                        self.status = detail;
                        publish(json!({"type":"room_error","text":self.status}))?;
                    }
                    refresh = true;
                }
            }
        }
        if let Some(link) = self.worker.as_mut() {
            let before = link.status.clone();
            match link.tick(room) {
                Ok(true) => {
                    self.status = format!("Session closed • {} turns", link.seq);
                    self.worker = None;
                    refresh = true;
                }
                Ok(false) => refresh |= link.status != before,
                Err(e) => {
                    self.status = format!("Session stopped. {e:#}");
                    if !link.key.is_empty() {
                        scheduler::failure(&mut room.data.db, &link.key, &self.status)?;
                    }
                    self.worker = None;
                    publish(json!({"type":"room_error","text":self.status}))?;
                    refresh = true;
                }
            }
        }
        match agent::flush_reads(&room.catalog.db, &room.id, &mut room.data.db) {
            Ok(n) => refresh |= n > 0,
            Err(e) => {
                let detail = format!("Read receipts are pending. {e:#}");
                if self.status != detail {
                    self.status = detail;
                    publish(json!({"type":"room_error","text":self.status}))?;
                }
            }
        }
        Ok(refresh)
    }
}

/// Remembers that a project was opened now. The overview lists the latest first.
pub(super) fn note_opened(catalog: &Connection, id: &str) -> Result<()> {
    catalog.execute(
        "INSERT OR REPLACE INTO opened_projects VALUES(?1,unixepoch('subsec'))",
        [id],
    )?;
    Ok(())
}

pub(super) struct Background {
    pub(super) id: String,
    pub(super) data: Workspace,
    stream: String,
    pub(super) workers: Workers,
}

impl Background {
    fn open(root: &Path, id: String) -> Result<Self> {
        Ok(Self {
            data: if id == NONE {
                no_project()?
            } else {
                new_project(root, &id, None)?
            },
            id,
            stream: nonce()?,
            workers: Workers::default(),
        })
    }

    // Keep the single room lock and catalogue. Only the project context
    // changes. Restore the selected project before propagating any error.
    fn exchange(&mut self, room: &mut Room) {
        std::mem::swap(&mut self.id, &mut room.id);
        std::mem::swap(&mut self.data, &mut room.data);
        std::mem::swap(&mut self.stream, &mut room.stream);
        std::mem::swap(&mut self.workers, &mut room.workers);
    }
}

impl Room {
    #[cfg(windows)]
    pub(super) fn launch_release(&self) -> Result<bool> {
        // A queued update belongs to the project that requested it, even
        // when the user is looking at another board. Only active turns
        // and checks need to finish before restarting the app.
        if !self.workers.idle() || self.background.iter().any(|entry| !entry.workers.idle()) {
            return Ok(false);
        }
        let projects = std::iter::once(&self.data).chain(self.background.iter().map(|p| &p.data));
        for project in projects {
            if !paused(&project.db)? && release::deploy::launch(&project.db)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn reconnect(&mut self) {
        match LocalTeam::reconnect(self) {
            Ok(local) => self.workers.local = local,
            Err(error) => self.workers.status = format!("Reconnect folder · {error:#}"),
        }
    }

    pub(super) fn resume_projects(&mut self, publish: &impl Fn(V) -> Result<()>) -> Result<()> {
        self.reconnect();
        let ids = self.catalog.db.prepare(
            "SELECT b.project FROM background_projects b JOIN projects p ON b.project=p.id WHERE p.active=0 AND p.archived=0"
        )?.query_map([],|r| r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for id in ids {
            match Background::open(&self.root, id.clone()) {
                Ok(mut entry) => {
                    entry.exchange(self);
                    self.reconnect();
                    entry.exchange(self);
                    self.background.push(entry);
                }
                Err(e) => publish(
                    json!({"type":"room_error","text":format!("Could not resume {id}: {e:#}")}),
                )?,
            }
        }
        Ok(())
    }

    /// Opens a project, or none for `NONE`. The one that was open keeps
    /// working in the background as long as its team has something to do.
    pub(super) fn select_project(&mut self, id: &str) -> Result<()> {
        if id == self.id {
            return Ok(());
        }
        let index = self.background.iter().position(|p| p.id == id);
        let tx = self
            .catalog
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("UPDATE projects SET active=0 WHERE active=1", [])?;
        if id != NONE {
            ensure!(
                tx.execute(
                    "UPDATE projects SET active=1 WHERE id=?1 AND archived=0",
                    [id]
                )? == 1,
                "Missing project"
            );
            note_opened(&tx, id)?;
        }
        let keep = self.workers.connected()
            || (!paused(&self.data.db)?
                && self.data.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM jobs WHERE state IN ('running','queued'))",
                    [],
                    |r| r.get::<_, bool>(0),
                )?);
        if keep {
            tx.execute(
                "INSERT OR IGNORE INTO background_projects VALUES(?1)",
                [&self.id],
            )?;
        }
        tx.execute("DELETE FROM background_projects WHERE project=?1", [id])?;
        let mut other = if let Some(i) = index {
            tx.commit()?;
            self.background.swap_remove(i)
        } else {
            let next = Background::open(&self.root, id.to_owned())?;
            tx.commit()?;
            next
        };
        other.exchange(self);
        if keep {
            self.background.push(other);
        }
        if index.is_none() {
            self.reconnect();
        }
        Ok(())
    }

    /// Puts a project away or takes it back. An archived project is not open
    /// and has no team at work out of sight. Taken back, its team rests until
    /// the project is opened.
    pub(super) fn archive_project(&mut self, id: &str) -> Result<()> {
        let archived: bool = self
            .catalog
            .db
            .query_row("SELECT archived FROM projects WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .context("Missing project")?;
        if !archived {
            let working = if id == self.id {
                !self.workers.idle()
            } else {
                self.background
                    .iter()
                    .any(|p| p.id == id && !p.workers.idle())
            };
            ensure!(
                !working,
                "Its team is at work. Pause the team, then archive the project"
            );
            if id == self.id {
                self.select_project(NONE)?;
            }
            self.background.retain(|p| p.id != id);
        }
        self.catalog
            .db
            .execute("DELETE FROM background_projects WHERE project=?1", [id])?;
        self.catalog.db.execute(
            "UPDATE projects SET archived=?2 WHERE id=?1",
            params![id, !archived],
        )?;
        Ok(())
    }

    fn tick_project(&mut self, publish: &impl Fn(V) -> Result<()>) -> Result<bool> {
        let mut workers = std::mem::take(&mut self.workers);
        let result = workers.tick(self, publish);
        self.workers = workers;
        result
    }

    pub(super) fn tick_projects(
        &mut self,
        publish: &impl Fn(V) -> Result<()>,
    ) -> Result<(bool, bool, Duration)> {
        let mut refresh = self.tick_project(publish)?;
        let mut busy = false;
        let mut wait = self.workers.wait();
        let mut background = std::mem::take(&mut self.background);
        for entry in &mut background {
            entry.exchange(self);
            let result = self.tick_project(&|event| {
                // Each project's durable records stay in its own journal.
                // Only errors should reach the foreground while browsing.
                if event["type"] == "room_error" || event["type"] == "refused" {
                    publish(event)?;
                }
                Ok(())
            });
            entry.exchange(self);
            match result {
                Ok(changed) => refresh |= changed,
                Err(error) => {
                    let detail = format!("{}: {error:#}", entry.id);
                    if entry.workers.status != detail {
                        entry.workers.status.clone_from(&detail);
                        publish(json!({"type":"room_error","text":detail}))?;
                    }
                    entry.workers.next_check = Instant::now() + Duration::from_secs(30);
                }
            }
            busy |= entry.workers.busy(&entry.data)?;
            wait = wait.min(entry.workers.wait());
        }
        self.background = background;
        Ok((refresh, busy, wait))
    }
}
