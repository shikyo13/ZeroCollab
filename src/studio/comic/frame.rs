//! The comic's frame: a dark sidebar with the project, its pages and what
//! waits for the owner, and a bar with the team's controls along the top.
use super::{
    super::{
        home::Waiting,
        shell::{Room, brand_mark},
    },
    *,
};
use design::{center, hit, icon, label, plain, plain_bold, rect};

/// Sidebar width for each amount of room.
const SIDE: f32 = 250.;
const SIDE_MEDIUM: f32 = 78.;
const SIDE_COMPACT: f32 = 48.;
/// Room beside the sidebar's parts, and between them.
const PAD: f32 = 16.;
/// The tile with the Z on it, its corner radius and its tilt.
const TILE: f32 = 54.;
const TILE_SMALL: f32 = 36.;
const TILE_ROUND: f32 = 12.;
const TILE_TILT: f32 = -0.07;
/// The Z's three strokes, and its ink outline at 32 points wide.
const MARK: [C; 3] = [
    C::from_rgb(0x61, 0x45, 0xd8),
    C::from_rgb(0x94, 0x75, 0xfe),
    C::from_rgb(0x08, 0x7c, 0x75),
];
const MARK_INK: f32 = 1.6;
/// Distance between page buttons, and the least that leaves the decision card
/// its place.
const ROW: f32 = 52.;
const ROW_LEAST: f32 = 40.;
const ROW_TIGHT: f32 = 27.;
/// Corner radius of the active page's button and of quiet keys.
const NAV_ROUND: f32 = 10.;
const GHOST_ROUND: f32 = 8.;
/// Height of the card with the next decision, and of its lettered key.
const DECISION: f32 = 252.;
const DECISION_KEY: f32 = 54.;
/// Height of the place for the way to all that waits, where that card is not.
const WAITS: f32 = 48.;
/// Height of the look keys at the foot, and of the keys in the top bar.
const FOOT: f32 = 34.;
const BAR: f32 = 36.;
/// Room beside the words of a quiet key, and for its symbol.
const GHOST_PAD: f32 = 13.;
const GHOST_SYMBOL: f32 = 22.;
/// How much a waiting lamp swells during a nudge.
const PULSE: f32 = 3.;

/// What a quiet key on the dark chrome shows.
struct Ghost<'a> {
    words: &'a str,
    symbol: &'a str,
    lamp: Option<C>,
}
impl Ghost<'_> {
    fn width(&self, g: &Painter) -> f32 {
        let words = g.layout_no_wrap(self.words.into(), plain_bold(14.), C::WHITE);
        let mark = !self.symbol.is_empty() || self.lamp.is_some();
        words.size().x + GHOST_PAD * 2. + if mark { GHOST_SYMBOL } else { 0. }
    }
}
/// A quiet key on the dark chrome around the page.
fn ghost(ui: &Ui, r: Rect, name: &str, face: &Ghost, c: &Palette) -> Response {
    let res = hit(ui, r, name, ("ghost", name));
    let g = ui.painter();
    let (fill, edge) = match (res.is_pointer_button_down_on(), res.hovered()) {
        (true, _) => (c.raised, c.chrome_quiet),
        (_, true) => (c.side, c.chrome_quiet),
        _ => (c.side, c.raised),
    };
    g.rect(r, GHOST_ROUND, fill, (2., edge), StrokeKind::Inside);
    let mark = if face.words.is_empty() {
        r.center()
    } else {
        r.left_center() + vec2(GHOST_PAD + 6., 0.)
    };
    if let Some(lamp) = face.lamp {
        design::glow(g, mark, 10., lamp, 90);
        g.circle_filled(mark, 5., lamp);
    } else if !face.symbol.is_empty() {
        icon(g, mark, face.symbol, c.chrome_ink, 16.);
    }
    if !face.words.is_empty() {
        let marked = face.lamp.is_some() || !face.symbol.is_empty();
        let x = r.center().x + if marked { GHOST_SYMBOL / 2. } else { 0. };
        center(
            g,
            x,
            r.center().y,
            face.words,
            plain_bold(14.),
            c.chrome_ink,
        );
    }
    res
}
/// A quiet key as wide as its words, in a row of an egui layout.
fn ghost_key(ui: &mut Ui, name: &str, face: &Ghost, c: &Palette) -> Response {
    let size = vec2(face.width(ui.painter()), BAR);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    ghost(ui, r, name, face, c)
}

impl Studio {
    pub(in crate::studio) fn comic_shell(
        &mut self,
        ctx: &egui::Context,
        p: Paint,
        status: &str,
        paused: bool,
        size: Room,
    ) {
        let c = Palette::new(self.appearance);
        let width = match size {
            Room::Compact => SIDE_COMPACT,
            Room::Medium => SIDE_MEDIUM,
            Room::Wide => SIDE,
        };
        egui::SidePanel::left("workspace_nav")
            .exact_width(width)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(c.side))
            .show(ctx, |ui| self.comic_side(ui, &c, size));
        // The bar holds the team's controls, and the menu where the sidebar
        // has no room for it.
        if self.closed() && size == Room::Wide {
            return;
        }
        let compact = size == Room::Compact;
        let side = if compact { 9 } else { 18 };
        egui::TopBottomPanel::top("project-head")
            .show_separator_line(false)
            .frame(Frame::new().fill(c.ground).inner_margin(Margin {
                left: side,
                right: side,
                top: 10,
                bottom: if compact { 9 } else { 6 },
            }))
            .show(ctx, |ui| self.comic_bar(ui, p, &c, (status, paused), size));
    }
    fn comic_side(&mut self, ui: &mut Ui, c: &Palette, size: Room) {
        let r = ui.max_rect();
        let g = ui.painter();
        g.vline(r.right() - 0.5, r.y_range(), (1., c.edge));
        let top = self.comic_project(ui, r, c, size);
        let foot = self.comic_foot(ui, r, c, size);
        let entries = self.destinations().len().max(1) as f32;
        // The page of all that waits shows the same with more room.
        let shown =
            size == Room::Wide && self.page != Page::Review && self.native && !self.closed();
        let waiting = shown.then(|| self.waiting()).flatten();
        let room = foot - top;
        let card = waiting.filter(|_| room - DECISION >= ROW_LEAST * entries);
        let taken = match &card {
            Some(_) => DECISION,
            None if shown => WAITS,
            None => 0.,
        };
        let step = ((room - taken) / entries).clamp(ROW_TIGHT, ROW);
        self.comic_pages(ui, r.with_min_y(top), step, c, size);
        if let Some(w) = card {
            let at = Rect::from_min_max(
                pos2(r.left() + PAD, foot - DECISION + 6.),
                pos2(r.right() - PAD - 1., foot - 10.),
            );
            self.comic_decision(ui, at, &w, c);
        } else if shown {
            let at = rect(
                r.left() + PAD,
                foot - WAITS + 2.,
                r.width() - PAD * 2. - 1.,
                BAR,
            );
            let words = self.waiting_words();
            let face = self.waiting_face(&words, c);
            if ghost(ui, at, &words, &face, c)
                .on_hover_text(WAITING)
                .clicked()
            {
                self.open_reviews();
            }
        }
    }
    /// The quiet key that leads to all that waits.
    fn waiting_face<'a>(&self, words: &'a str, c: &Palette) -> Ghost<'a> {
        let calls = self.waiting_count() > 0;
        Ghost {
            words,
            symbol: "",
            lamp: Some(if calls { c.red } else { c.chrome_quiet }),
        }
    }
    /// The tile with the Z, and the project beside it. Returns where the
    /// pages start.
    fn comic_project(&mut self, ui: &mut Ui, r: Rect, c: &Palette, size: Room) -> f32 {
        let wide = size == Room::Wide;
        let side = if size == Room::Compact {
            TILE_SMALL
        } else {
            TILE
        };
        let at = if wide {
            r.min + vec2(PAD + side / 2., PAD + 1. + side / 2.)
        } else {
            pos2(r.center().x - 1., r.top() + 12. + side / 2.)
        };
        let tile = Rect::from_center_size(at, Vec2::splat(side));
        let name = self.logo_name();
        let res = hit(ui, tile, name, "brand").on_hover_text(name);
        let g = ui.painter();
        let tilt = if res.hovered() { 0. } else { TILE_TILT };
        let round = TILE_ROUND * side / TILE;
        tilted_box(g, at, tile.size() / 2., (round, tilt), c.yellow, c.ink);
        let mark = side * 0.6;
        let edge = Stroke::new(MARK_INK * mark / 32., c.ink);
        brand_mark(g, at, mark, MARK, edge, tilt);
        if res.clicked() {
            self.press_logo();
        }
        if !wide {
            return tile.bottom() + 14.;
        }
        let x = tile.right() + 13.;
        let line = Rect::from_min_max(
            pos2(x, tile.top() - 2.),
            pos2(r.right() - 8., tile.top() + 24.),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(line), |ui| {
            let ink = c.chrome_ink;
            let limit = 15;
            self.project_menu(ui, limit, |name| {
                Button::new(T::new(name).font(plain_bold(16.)).color(ink)).frame(false)
            });
        });
        if self.closed() {
            return tile.bottom() + PAD;
        }
        let (done, total) = (self.board.lane(4).len(), self.board.all.len());
        let g = ui.painter();
        label(
            g,
            x,
            tile.top() + 32.,
            format!("{done} of {total} done"),
            plain(13.5),
            c.chrome_quiet,
        );
        let bar = rect(x, tile.bottom() - 9., r.right() - PAD - x, 9.);
        self.done_bar(g, bar, total, c);
        tile.bottom() + PAD
    }
    /// Finished tasks in the colours of the agents that did them.
    fn done_bar(&self, g: &Painter, r: Rect, total: usize, c: &Palette) {
        const ROUND: f32 = 5.;
        g.rect_filled(r, ROUND, c.raised);
        let step = r.width() / total.max(1) as f32;
        let done = self.board.lane(4);
        let mut owners: Vec<&str> = done.iter().map(|t| t.owner()).collect();
        owners.sort_unstable();
        let last = owners.len().saturating_sub(1);
        for (i, owner) in owners.into_iter().enumerate() {
            let hue = if owner.is_empty() {
                c.chrome_quiet
            } else {
                self.crew.look(owner).hue(false)
            };
            let part = rect(r.left() + i as f32 * step, r.top(), step + 0.5, r.height());
            let corner = |on: bool| if on { ROUND as u8 } else { 0 };
            let round = egui::CornerRadius {
                nw: corner(i == 0),
                sw: corner(i == 0),
                ne: corner(i == last && last + 1 == total),
                se: corner(i == last && last + 1 == total),
            };
            g.rect_filled(part, round, hue);
        }
        g.rect_stroke(r, ROUND, (1.5, c.edge), StrokeKind::Inside);
    }
    fn comic_pages(&mut self, ui: &mut Ui, r: Rect, step: f32, c: &Palette, size: Room) {
        let wide = size == Room::Wide;
        let side = if wide { PAD } else { 7. };
        let running = !items(&self.runtime, "runs").is_empty();
        for (i, (page, name)) in self.destinations().into_iter().enumerate() {
            let row = rect(
                r.left() + side,
                r.top() + i as f32 * step,
                r.width() - side * 2. - 1.,
                step - 5.,
            );
            let res = hit(ui, row, name, ("nav", name)).on_hover_text(name);
            let on = self.showing(page, name);
            let g = ui.painter();
            if on {
                g.rect_filled(row.translate(Vec2::splat(4.)), NAV_ROUND, c.shadow);
                g.rect(
                    row,
                    NAV_ROUND,
                    c.yellow,
                    (LINE_INK, c.ink),
                    StrokeKind::Inside,
                );
            } else if res.hovered() {
                g.rect_filled(row, NAV_ROUND, c.raised);
            }
            let ink = if on { c.ink } else { c.chrome_ink };
            let stacked = size == Room::Medium && step > 50.;
            let at = if wide {
                row.left_center() + vec2(26., 0.)
            } else {
                row.center() - vec2(0., if stacked { 8. } else { 0. })
            };
            icon(g, at, name, ink, 21.);
            if wide {
                let font = if on { plain_bold(16.5) } else { plain(16.5) };
                label(g, row.left() + 50., at.y - 0.5, name, font, ink);
            } else if stacked {
                center(g, at.x, row.bottom() - 11., name, plain(12.), ink);
            }
            let lamp = match name {
                "Board" if self.waiting_count() > 0 => Some((c.red, true)),
                "Live" if running => Some((c.green, false)),
                _ => None,
            };
            if let Some((hue, calls)) = lamp {
                let spot = if wide {
                    row.right_center() - vec2(19., 0.)
                } else {
                    at + vec2(13., -9.)
                };
                let swell = if calls { PULSE * nudge(ui.ctx()) } else { 0. };
                ui.painter().circle_filled(spot, 5.5 + swell, hue);
            }
            if res.clicked() {
                self.go(page, name);
            }
        }
    }
    /// The next decision, with the keys that make it.
    fn comic_decision(&mut self, ui: &Ui, r: Rect, w: &Waiting, c: &Palette) {
        let g = ui.painter();
        g.rect(r, 12., c.ground, (LINE_INK, c.edge), StrokeKind::Inside);
        g.rect_stroke(r.shrink(LINE_INK), 9., (2., c.raised), StrokeKind::Inside);
        halftone(g, r.shrink(6.), design::alpha(c.edge, 60));
        let inner = r.shrink(17.);
        let title = g.layout_job(lettered("Needs you:", 25., c.yellow, 0.03));
        let at = pos2(inner.left() + title.size().x / 2., inner.top() + 13.);
        effect(g, at, "Needs you:", 25., c.yellow, HEADING_TILT, c);
        let count = self.waiting_count();
        if count > 1 {
            let words = format!("1 of {count}");
            design::right(g, inner.right(), at.y, words, plain(13.), c.chrome_quiet);
        }
        let from = if w.who.is_empty() {
            "Ready for you".to_owned()
        } else {
            format!("{} {}", dashboard::sentence(&w.who), w.kind.did())
        };
        let y = inner.top() + 42.;
        label(g, inner.left(), y, from, plain(13.5), c.chrome_quiet);
        design::text_rect(
            g,
            rect(inner.left(), y + 10., inner.width(), 42.),
            &w.title,
            plain(14.5),
            c.chrome_ink,
            2,
        );
        let quiet = rect(inner.left(), inner.bottom() - 38., inner.width(), 38.);
        let bright = rect(
            inner.left(),
            quiet.top() - 12. - DECISION_KEY,
            inner.width() - 2.,
            DECISION_KEY,
        );
        let closer = format!("{}: {}", w.kind.key(), w.title);
        let mut open = false;
        if w.quick {
            let approve = format!("Approve {}", w.title);
            if pow_at(ui, bright, &approve, "Approve", Pow::Yellow, 25., c).clicked() {
                self.approve(w);
            }
            let face = Ghost {
                words: "Look closer",
                symbol: "",
                lamp: None,
            };
            open = ghost(ui, quiet, &closer, &face, c).clicked();
        } else {
            open |= pow_at(ui, bright, &closer, w.kind.key(), Pow::Yellow, 21., c).clicked();
        }
        if open {
            self.look_closer(w);
        }
    }
    /// The keys for the look, light and motion. Returns their top.
    fn comic_foot(&mut self, ui: &Ui, r: Rect, c: &Palette, size: Room) -> f32 {
        let wide = size == Room::Wide;
        let side = if wide { PAD } else { r.width() / 2. - 18. };
        let bottom = r.bottom() - 12.;
        self.look_keys(|i, name, symbol, on| {
            let small = 36.;
            let place = if wide {
                let first = r.width() - PAD * 2. - 1. - (small + 7.) * 2.;
                let x = if i == 0 {
                    0.
                } else {
                    first + 7. + (i - 1) as f32 * (small + 7.)
                };
                rect(
                    r.left() + side + x,
                    bottom - FOOT,
                    if i == 0 { first } else { small },
                    FOOT,
                )
            } else {
                rect(
                    r.left() + side,
                    bottom - FOOT - i as f32 * (FOOT + 6.),
                    small,
                    FOOT,
                )
            };
            let worded = wide && i == 0;
            let face = Ghost {
                words: if worded { name } else { "" },
                symbol,
                lamp: None,
            };
            let res = ghost(ui, place, name, &face, c);
            if on {
                ui.painter().rect_stroke(
                    place,
                    GHOST_ROUND,
                    (2., c.chrome_quiet),
                    StrokeKind::Inside,
                );
            }
            res.on_hover_text(name).clicked()
        });
        let rows = if wide { 1. } else { 3. };
        bottom - rows * (FOOT + 6.)
    }
    /// The team's controls along the top.
    fn comic_bar(
        &mut self,
        ui: &mut Ui,
        p: Paint,
        c: &Palette,
        (status, paused): (&str, bool),
        size: Room,
    ) {
        let bar = rect(
            ui.cursor().left(),
            ui.cursor().top(),
            ui.available_width(),
            BAR,
        );
        ui.horizontal(|ui| {
            ui.set_height(BAR);
            match size {
                Room::Wide => {
                    self.comic_search(ui, c);
                    self.comic_team(ui, Some(bar.center()), status, paused, c);
                }
                Room::Medium | Room::Compact => {
                    let (limit, ink) = (if size == Room::Compact { 14 } else { 30 }, c.chrome_ink);
                    self.project_menu(ui, limit, |name| {
                        Button::new(T::new(name).font(plain_bold(15.)).color(ink)).frame(false)
                    });
                }
            }
            if self.closed() {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.comic_run(ui, paused, c);
                if !self.native {
                    return;
                }
                if size == Room::Wide {
                    self.roster_faces(ui, p, 6);
                    return;
                }
                self.comic_team(ui, None, status, paused, c);
                let words = match (size, self.waiting_count()) {
                    (Room::Compact, n) => n.to_string(),
                    (_, 0) => "Review".into(),
                    (_, n) => format!("Review  {n}"),
                };
                let face = self.waiting_face(&words, c);
                let name = self.waiting_words();
                if ghost_key(ui, &name, &face, c)
                    .on_hover_text(WAITING)
                    .clicked()
                {
                    self.open_reviews();
                }
                if size == Room::Medium {
                    if ui.available_width() > 300. {
                        self.roster_faces(ui, p, 5);
                    }
                    if ui.available_width() > 150. {
                        self.comic_search(ui, c);
                    }
                }
            });
        });
    }
    fn comic_search(&mut self, ui: &mut Ui, c: &Palette) {
        let words = "Search   Ctrl K";
        let face = Ghost {
            words,
            symbol: "Search",
            lamp: None,
        };
        if ghost_key(ui, words, &face, c).clicked() {
            self.finder.start();
        }
    }
    /// What the team is doing, which opens its queue. `middle` places it by
    /// its centre.
    fn comic_team(
        &mut self,
        ui: &mut Ui,
        middle: Option<Pos2>,
        status: &str,
        paused: bool,
        c: &Palette,
    ) {
        if !self.native {
            return;
        }
        let (working, queued) = self.workload();
        let mut words = if working > 0 {
            format!("{working} working")
        } else {
            self.team_state(status, paused)
        };
        if working > 0 && queued > 0 {
            words = format!("{words}, {queued} queued");
        }
        let lamp = if working > 0 {
            LAMP
        } else if paused {
            c.red
        } else if queued > 0 {
            c.yellow
        } else {
            c.chrome_quiet
        };
        let face = Ghost {
            words: &words,
            symbol: "",
            lamp: Some(lamp),
        };
        let name = format!("Queue, {words}");
        let res = match middle {
            Some(at) => {
                let size = vec2(face.width(ui.painter()), BAR);
                ghost(ui, Rect::from_center_size(at, size), &name, &face, c)
            }
            None => ghost_key(ui, &name, &face, c),
        };
        if res.on_hover_text("Open the work queue").clicked() {
            self.open_queue();
        }
    }
    /// The key that pauses, resumes or starts the team.
    fn comic_run(&mut self, ui: &mut Ui, paused: bool, c: &Palette) {
        let (caption, running, can) = self.run_state(paused);
        let face = Ghost {
            words: caption,
            symbol: if running { "Pause" } else { "Play" },
            lamp: None,
        };
        let pressed = ui
            .add_enabled_ui(can, |ui| {
                if running || !can {
                    return ghost_key(ui, caption, &face, c).clicked();
                }
                let size = vec2(face.width(ui.painter()), BAR - 4.);
                let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                pow_at(ui, r, caption, caption, Pow::Yellow, 16., c).clicked()
            })
            .inner;
        if pressed {
            self.toggle_run();
        }
    }
}
/// What the way to all that waits leads to.
const WAITING: &str = "What waits for you, and what teammates asked each other";
/// Tilt of the decision card's heading.
const HEADING_TILT: f32 = -0.035;
/// The lamp of a team at work.
pub(super) const LAMP: C = C::from_rgb(0x3d, 0xdc, 0x84);
