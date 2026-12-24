//! Settings on the console: a knob, levers and lamps on four modules.
use super::{
    super::{
        files::Access,
        preferences::{Prefs, Processor, Set, USUAL_TEAM},
        rooms::Tab,
    },
    *,
};
use design::{Use, rect};
use egui::Ui;

const GAP: f32 = 12.;
/// Least width of a module, and height of a row of them.
const MODULE: f32 = 250.;
const TALL: f32 = 440.;
const PAD: Vec2 = vec2(20., 16.);
const KNOB: f32 = 96.;
const KEY: f32 = 42.;
const LEVER: f32 = 44.;

pub fn draw(ui: &mut Ui, prefs: &Prefs, free: bool, p: Paint) -> Option<Set> {
    let width = ui.available_width();
    let columns = ((width + GAP) / (MODULE + GAP)).floor().clamp(1., 4.);
    let columns = if columns == 3. { 2. } else { columns };
    let w = (width - GAP * (columns - 1.)) / columns;
    let modules = 4. / columns * (TALL + GAP);
    let under = prefs.processor.as_ref().map_or(0., |_| under(width));
    let area = design::block(ui, modules + under);
    // Every key drawn moves egui's own place on, which would leave the page with
    // empty room to scroll into. In here it moves nothing outside.
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(area));
    let mut set = None;
    for i in 0..4 {
        let (column, row) = (i as f32 % columns, (i as f32 / columns).floor());
        let r = rect(
            area.left() + column * (w + GAP),
            area.top() + row * (TALL + GAP),
            w,
            TALL,
        );
        module(ui.painter(), r, p);
        screws(ui.painter(), r, p);
        let mut stack = Stack {
            room: r.shrink2(PAD),
            p,
            free,
        };
        let answer = match i {
            0 => at_once(ui, &mut stack, prefs),
            1 => routine(ui, &mut stack, prefs),
            2 => alerts(ui, &mut stack, prefs),
            _ => finish(ui, &mut stack, prefs),
        };
        set = answer.or(set);
    }
    if let Some(now) = &prefs.processor {
        let r = area.with_min_y(area.top() + modules);
        set = processor(ui, r, now, p).or(set);
    }
    set
}
/// Least width of the module under the others with its lights beside its keys.
const WIDE: f32 = 640.;
/// Height of that module on a page of this width.
fn under(width: f32) -> f32 {
    if width >= WIDE { 140. } else { 268. }
}
/// The module under the others: a display and keys, a row of lights and what
/// they mean.
fn processor(ui: &mut Ui, r: Rect, now: &Processor, p: Paint) -> Option<Set> {
    const LEFT: f32 = 330.;
    const GLASS: Vec2 = vec2(136., 62.);
    const DIGITS: f32 = 38.;
    const BAR: f32 = 26.;
    let wide = r.width() >= WIDE;
    module(ui.painter(), r, p);
    screws(ui.painter(), r, p);
    let mut stack = Stack {
        room: r.shrink2(PAD),
        p,
        free: true,
    };
    stack.title(ui, Processor::NAME);
    stack.take(8.);
    let room = stack.room;
    let left = if wide {
        room.with_max_x(room.left() + LEFT)
    } else {
        room
    };
    let glass = Rect::from_min_size(left.min, GLASS);
    let g = ui.painter().clone();
    display(&g, glass, p);
    let share = now.share.to_string();
    let at = pos2(glass.left() + 14., glass.center().y - DIGITS / 2.);
    digits(&g, at, DIGITS, &share, DISPLAY_INK);
    let at = glass.right_center() - vec2(12., 0.);
    lit(&g, at, egui::Align2::RIGHT_CENTER, "%", 22., AMBER);
    let mut set = None;
    let keys = left.with_min_x(glass.right() + 12.);
    let w = (keys.width() - 8.) / 2.;
    for (i, (name, up)) in [("Lower", false), ("Raise", true)].into_iter().enumerate() {
        let x = keys.left() + i as f32 * (w + 8.);
        let b = rect(x, glass.center().y - KEY / 2., w, KEY);
        let step = now.stepped(up);
        ui.add_enabled_ui(step.is_some(), |ui| {
            if design::button(ui, b, name, "", p, Use::Plain) {
                set = step;
            }
        });
    }
    let rest = if wide {
        room.with_min_x(left.right() + 22.)
    } else {
        room.with_min_y(glass.bottom() + 12.)
    };
    let bar = rest.with_max_y(rest.top() + BAR);
    let (level, res, picked) = now.slide(ui, bar);
    display(&g, bar, p);
    let on = level.round() as usize;
    let inner = bar.shrink2(vec2(6., 6.));
    lights(&g, inner, on, Processor::STEPS.into(), AMBER);
    if res.has_focus() {
        g.rect_stroke(bar, 5., (2., p.focus), StrokeKind::Outside);
    }
    let under = rest.with_min_y(bar.bottom() + 9.);
    let words = g.layout(now.meaning(), design::plain(13.5), p.quiet, under.width());
    g.galley(under.min, words, p.quiet);
    picked.or(set)
}
/// A module filled from the top.
struct Stack {
    room: Rect,
    p: Paint,
    free: bool,
}
impl Stack {
    fn take(&mut self, h: f32) -> Rect {
        let r = self.room.with_max_y(self.room.top() + h);
        self.room.min.y += h;
        r
    }
    fn title(&mut self, ui: &Ui, words: &str) {
        let r = self.take(24.);
        let c = self.p.ink;
        let words = words.to_uppercase();
        let font = design::bold(13.5);
        design::center(ui.painter(), r.center().x, r.center().y, words, font, c);
    }
    fn note(&mut self, ui: &Ui, words: &str) {
        let r = self.room;
        let mut job = egui::text::LayoutJob::simple(
            words.into(),
            design::plain(13.5),
            self.p.quiet,
            r.width(),
        );
        job.halign = egui::Align::Center;
        let words = ui.painter().layout_job(job);
        let h = words.size().y;
        ui.painter()
            .galley(pos2(r.center().x, r.top()), words, self.p.quiet);
        self.take(h + 8.);
    }
    /// A lever under its name, with the word for where it stands.
    fn lever(&mut self, ui: &Ui, name: &str, word: &str, on: bool, free: bool) -> bool {
        self.title(ui, name);
        let r = self.take(LEVER + 38.);
        let spot = Rect::from_center_size(r.center(), vec2(130., r.height() - 6.));
        let res = ui.interact(spot, ui.id().with(("lever", name)), egui::Sense::click());
        let kind = egui::WidgetType::Checkbox;
        res.widget_info(|| egui::WidgetInfo::selected(kind, free, on, name));
        let up = ui.ctx().animate_bool_with_time(res.id, on, 0.15);
        let mut g = ui.painter().clone();
        if !free {
            g.multiply_opacity(0.5);
        }
        let at = pos2(r.center().x, r.top() + 6. + LEVER / 2.);
        lever(&g, at, LEVER, up, self.p);
        let c = if res.hovered() && free {
            ORANGE
        } else {
            self.p.ink
        };
        let y = at.y + LEVER / 2. + 14.;
        design::center(&g, at.x, y, word.to_uppercase(), design::bold(12.), c);
        if res.has_focus() {
            let edge = (2., self.p.focus);
            g.rect_stroke(spot, 5., edge, StrokeKind::Outside);
        }
        res.clicked() && free
    }
    /// Keys side by side, the chosen one held down. Returns the one pressed.
    fn keys(&mut self, ui: &mut Ui, names: &[(&str, bool)], free: bool) -> Option<usize> {
        let r = self.take(KEY + 10.);
        let w = (r.width() - 8. * (names.len() - 1) as f32) / names.len() as f32;
        let mut picked = None;
        ui.add_enabled_ui(free, |ui| {
            for (i, (name, on)) in names.iter().enumerate() {
                let b = rect(r.left() + i as f32 * (w + 8.), r.top(), w, KEY);
                let purpose = if *on { Use::On } else { Use::Plain };
                if design::button(ui, b, name, "", self.p, purpose) && !on {
                    picked = Some(i);
                }
            }
        });
        picked
    }
}
fn at_once(ui: &mut Ui, s: &mut Stack, prefs: &Prefs) -> Option<Set> {
    s.title(ui, "Agents at once");
    let mut set = None;
    let r = s.take(KNOB + 42.);
    let n = prefs.at_once.unwrap_or(USUAL_TEAM + 1);
    let most = n.max(USUAL_TEAM + 1);
    let turn = (n - 1) as f32 / (most - 1) as f32;
    let id = ui.id().with("at-once");
    let spot = Rect::from_center_size(r.center(), Vec2::splat(KNOB));
    let name = "Agents at once: press for one more, right-click for one fewer";
    let res = ui.interact(spot, id, egui::Sense::click());
    let res = res.on_hover_text(name);
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, s.free, name));
    let turn = ui
        .ctx()
        .animate_value_with_time(id.with("turn"), turn, 0.18);
    let stops = (USUAL_TEAM + 1) as usize;
    knob(ui.painter(), r.center(), KNOB, turn, stops, s.p);
    if s.free && res.clicked() {
        set = Some(Set::AtOnce(prefs.stepped(true)));
    } else if s.free && res.secondary_clicked() {
        set = Some(Set::AtOnce(prefs.stepped(false)));
    }

    let glass = s.take(88.);
    let g = ui.painter().clone();
    display(&g, glass, s.p);
    let left = pos2(glass.left() + 18., glass.center().y);
    match prefs.at_once {
        Some(n) => {
            const DIGITS: f32 = 52.;
            digits(
                &g,
                left - vec2(0., DIGITS / 2.),
                DIGITS,
                &n.to_string(),
                DISPLAY_INK,
            );
        }
        None => {
            lit(
                &g,
                left,
                egui::Align2::LEFT_CENTER,
                "NO LIMIT",
                22.,
                DISPLAY_INK,
            );
        }
    }
    let busy = format!("{} WORKING NOW", prefs.working);
    let at = glass.right_center() - vec2(16., 0.);
    lit(&g, at, egui::Align2::RIGHT_CENTER, &busy, 13., AMBER);
    s.take(14.);
    let names = [
        ("Fewer", false),
        ("More", false),
        ("No limit", prefs.at_once.is_none()),
    ];
    match s.keys(ui, &names, s.free) {
        Some(0) => Some(Set::AtOnce(prefs.stepped(false))),
        Some(1) => Some(Set::AtOnce(prefs.stepped(true))),
        Some(_) => Some(Set::AtOnce(None)),
        None => set,
    }
}
fn routine(ui: &mut Ui, s: &mut Stack, prefs: &Prefs) -> Option<Set> {
    let mut set = None;
    let on = prefs.check_ins == Some(true);
    let free = s.free && prefs.check_ins.is_some();
    if s.lever(ui, "Automatic check-ins", &prefs.rhythm(), on, free) {
        set = Some(Set::CheckIns(!on));
    }
    s.take(10.);
    let word = if prefs.ready_tasks { "On" } else { "Off" };
    if s.lever(ui, "Start ready tasks", word, prefs.ready_tasks, s.free) {
        set = Some(Set::ReadyTasks(!prefs.ready_tasks));
    }
    s.take(18.);
    match s.keys(ui, &[("Change times", false), ("Back up", false)], true) {
        Some(0) => Some(Set::More(Tab::Manager)),
        Some(_) => Some(Set::More(Tab::Backups)),
        None => set,
    }
}
fn alerts(ui: &mut Ui, s: &mut Stack, prefs: &Prefs) -> Option<Set> {
    let mut set = None;
    s.title(ui, "Tell me when");
    s.take(10.);
    for (name, on) in [("Something needs me", true), ("Never", false)] {
        if s.keys(ui, &[(name, prefs.alerts == on)], s.free).is_some() {
            set = Some(Set::Alerts(on));
        }
    }
    s.note(ui, "The taskbar flashes for a new review or a stopped job.");
    s.take(14.);
    s.title(ui, "Project files");
    s.take(10.);
    for a in Access::ALL {
        let chosen = a == prefs.access;
        if s.keys(ui, &[(a.words(), chosen)], s.free && prefs.paused)
            .is_some()
        {
            set = Some(Set::Access(a));
        }
    }
    if !prefs.paused {
        s.note(ui, "Pause the team to change this.");
    }
    set
}
fn finish(ui: &mut Ui, s: &mut Stack, prefs: &Prefs) -> Option<Set> {
    let look = prefs.look;
    let mut set = None;
    s.title(ui, "Look");
    s.take(10.);
    let looks = Style::ALL.map(|style| (style.name(), style == look.style));
    if let Some(i) = s.keys(ui, &looks, true) {
        let style = Style::ALL[i];
        set = Some(Set::Look(Appearance { style, ..look }));
    }
    s.take(12.);
    let word = if look.light { "Aluminium" } else { "Black" };
    if s.lever(ui, "Panel finish", word, look.light, true) {
        set = Some(Set::Look(Appearance {
            light: !look.light,
            ..look
        }));
    }
    s.take(10.);
    let word = if prefs.motion { "On" } else { "Off" };
    if s.lever(ui, "Animated crew", word, prefs.motion, true) {
        set = Some(Set::Motion(!prefs.motion));
    }
    set
}
