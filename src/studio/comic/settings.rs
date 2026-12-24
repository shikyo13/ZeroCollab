//! Settings in the comic: captioned panels with ink ticks and stamped words.
use super::{
    super::{
        files::Access,
        preferences::{Prefs, Processor, Set},
        rooms::Tab,
    },
    *,
};
use design::{alpha, rect};

const GAP: f32 = 14.;
/// Least width of a panel, and the height that fits its words at that width.
const PANEL: f32 = 280.;
const TALL: f32 = 250.;

pub fn draw(ui: &mut Ui, prefs: &Prefs, free: bool, p: Paint) -> Option<Set> {
    let c = Palette::new(p.look);
    let width = ui.available_width() - 4.;
    let columns = ((width + GAP) / (PANEL + GAP)).floor().clamp(1., 3.);
    let w = (width - GAP * (columns - 1.)) / columns;
    let rows = (6. / columns).ceil();
    let panels = rows * (TALL + GAP);
    let under = prefs.processor.as_ref().map_or(0., |_| under(width));
    let area = design::block(ui, panels + under);
    // Every key drawn moves egui's own place on, which would leave the page with
    // empty room to scroll into. In here it moves nothing outside.
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(area));
    let mut set = None;
    for (i, name) in [
        "Agents at once",
        "Check-ins and backups",
        "Tell me when",
        "Project files",
        "The page",
        "Motion",
    ]
    .into_iter()
    .enumerate()
    {
        let (column, row) = (i as f32 % columns, (i as f32 / columns).floor());
        let r = rect(
            area.left() + column * (w + GAP),
            area.top() + row * (TALL + GAP),
            w,
            TALL,
        );
        let inner = design::captioned(ui, r, name, p);
        let builder = egui::UiBuilder::new().max_rect(inner).id_salt(name);
        let ui = &mut ui.new_child(builder);
        ui.spacing_mut().item_spacing = vec2(9., 9.);
        let answer = match i {
            0 => at_once(ui, prefs, free, p, &c),
            1 => routine(ui, prefs, free, p, &c),
            2 => alerts(ui, prefs, free, p, &c),
            3 => files(ui, prefs, free, p, &c),
            4 => page(ui, prefs, &c),
            _ => tick(ui, prefs.motion, "Animated crew and page turns", true, p)
                .then_some(Set::Motion(!prefs.motion)),
        };
        set = answer.or(set);
    }
    if let Some(now) = &prefs.processor {
        let r = rect(area.left(), area.top() + panels, width, under);
        set = processor(ui, r, now, p, &c).or(set);
    }
    set
}
/// Least width of the strip under the panels with its bar beside its keys.
const WIDE: f32 = 640.;
/// Height of that strip on a page of this width.
fn under(width: f32) -> f32 {
    if width >= WIDE { 134. } else { 232. }
}
/// The strip under the panels: keys and the share, a bar and what it means.
fn processor(ui: &mut Ui, r: Rect, now: &Processor, p: Paint, c: &Palette) -> Option<Set> {
    const KEYS: Vec2 = vec2(236., 58.);
    const KEY: Vec2 = vec2(60., 50.);
    const BAR: f32 = 28.;
    let wide = r.width() >= WIDE;
    let inner = design::captioned(ui, r, Processor::NAME, p);
    let mut set = None;
    let down = Rect::from_min_size(inner.min, KEY);
    let up = down.translate(vec2(KEYS.x - KEY.x, 0.));
    for (b, sign, name) in [
        (down, "–", "Less processor for agents"),
        (up, "+", "More processor for agents"),
    ] {
        let step = now.stepped(sign == "+");
        ui.add_enabled_ui(step.is_some(), |ui| {
            if pow_at(ui, b, name, sign, Pow::Plain, 30., c).clicked() {
                set = step;
            }
        });
    }
    let middle = (down.right() + up.left()) / 2.;
    let share = format!("{}%", now.share);
    let font = lettering(38.);
    design::center(ui.painter(), middle, down.center().y, share, font, c.words);

    let rest = if wide {
        inner.with_min_x(inner.left() + KEYS.x + 26.)
    } else {
        inner.with_min_y(inner.top() + KEYS.y + 10.)
    };
    let bar = rest.with_max_y(rest.top() + BAR);
    let (level, res, picked) = now.slide(ui, bar);
    let g = ui.painter();
    g.rect_filled(bar, 0., c.balloon);
    let step = bar.width() / f32::from(Processor::STEPS);
    let filled = bar.with_max_x(bar.left() + level * step);
    g.rect_filled(filled, 0., if res.hovered() { c.orange } else { c.yellow });
    for i in 1..Processor::STEPS {
        let x = bar.left() + f32::from(i) * step;
        g.vline(x, bar.y_range(), (1.5, c.ink));
    }
    g.rect_stroke(bar, 0., (3., c.ink), StrokeKind::Inside);
    focus(ui, &res, bar, c);
    let words = rest.with_min_y(bar.bottom() + 9.);
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(words));
    note(ui, &now.meaning(), p);
    picked.or(set)
}
fn note(ui: &mut Ui, text: &str, p: Paint) {
    ui.add(egui::Label::new(egui::RichText::new(text).font(hand(16.)).color(p.quiet)).wrap());
}
fn at_once(ui: &mut Ui, prefs: &Prefs, free: bool, p: Paint, c: &Palette) -> Option<Set> {
    const KEY: Vec2 = vec2(60., 50.);
    let r = design::block(ui, KEY.y + 8.);
    let mut set = None;
    let down = Rect::from_min_size(r.min, KEY);
    let up = down.translate(vec2(KEY.x + 76., 0.));
    let least = prefs.at_once == Some(1);
    for (b, sign, name, on) in [
        (down, "–", "Fewer agents at once", free && !least),
        (up, "+", "More agents at once", free),
    ] {
        ui.add_enabled_ui(on, |ui| {
            if pow_at(ui, b, name, sign, Pow::Plain, 30., c).clicked() {
                set = Some(Set::AtOnce(prefs.stepped(sign == "+")));
            }
        });
    }
    let middle = (down.right() + up.left()) / 2.;
    let g = ui.painter();
    match prefs.at_once {
        Some(n) => design::center(g, middle, down.center().y, n, lettering(48.), c.words),
        None => design::center(g, middle, down.center().y, "All", lettering(32.), c.words),
    }
    let none = prefs.at_once.is_none();
    if chip_row(ui, &[("No limit", none)], free, c).is_some() && !none {
        set = Some(Set::AtOnce(None));
    }
    let words = match prefs.at_once {
        Some(1) => "One teammate works at a time.".into(),
        Some(n) => format!("Up to {n} teammates work at the same time."),
        None => "Every teammate may work at the same time.".to_owned(),
    };
    note(ui, &words, p);
    set
}
fn routine(ui: &mut Ui, prefs: &Prefs, free: bool, p: Paint, c: &Palette) -> Option<Set> {
    let mut set = None;
    let on = prefs.check_ins == Some(true);
    let name = format!("Automatic check-ins: {}", prefs.rhythm().to_lowercase());
    if tick(ui, on, &name, free && prefs.check_ins.is_some(), p) {
        set = Some(Set::CheckIns(!on));
    }
    if tick(
        ui,
        prefs.ready_tasks,
        "Start ready tasks by themselves",
        free,
        p,
    ) {
        set = Some(Set::ReadyTasks(!prefs.ready_tasks));
    }
    ui.horizontal(|ui| {
        for (name, tab) in [("Change times", Tab::Manager), ("Back up", Tab::Backups)] {
            if pow(ui, name, Pow::Plain, 16., c).clicked() {
                set = Some(Set::More(tab));
            }
        }
    });
    set
}
fn alerts(ui: &mut Ui, prefs: &Prefs, free: bool, p: Paint, c: &Palette) -> Option<Set> {
    let options = [
        ("Something needs me", prefs.alerts),
        ("Never", !prefs.alerts),
    ];
    let picked = chip_row(ui, &options, free, c);
    note(
        ui,
        "The taskbar flashes for a new review or a stopped job.",
        p,
    );
    picked.map(|i| Set::Alerts(i == 0))
}
fn files(ui: &mut Ui, prefs: &Prefs, free: bool, p: Paint, c: &Palette) -> Option<Set> {
    let options = Access::ALL.map(|a| (a.words(), a == prefs.access));
    let picked = chip_row(ui, &options, free && prefs.paused, c);
    let words = if prefs.paused {
        prefs.access.meaning().to_owned()
    } else {
        format!("{} Pause the team to change this.", prefs.access.meaning())
    };
    note(ui, &words, p);
    picked.map(|i| Set::Access(Access::ALL[i]))
}
fn page(ui: &mut Ui, prefs: &Prefs, c: &Palette) -> Option<Set> {
    let look = prefs.look;
    let mut set = None;
    let looks = Style::ALL.map(|s| (s.name(), s == look.style));
    if let Some(i) = chip_row(ui, &looks, true, c) {
        let style = Style::ALL[i];
        set = Some(Set::Look(Appearance { style, ..look }));
    }
    let papers = [("Newsprint", !look.night), ("Night edition", look.night)];
    if let Some(i) = chip_row(ui, &papers, true, c) {
        set = Some(Set::Look(Appearance {
            night: i == 1,
            ..look
        }));
    }
    let frames = [("Light frame", look.light), ("Dark frame", !look.light)];
    if let Some(i) = chip_row(ui, &frames, true, c) {
        set = Some(Set::Look(Appearance {
            light: i == 0,
            ..look
        }));
    }
    set
}

/// A tick box. Returns whether it was pressed.
fn tick(ui: &mut Ui, on: bool, name: &str, free: bool, p: Paint) -> bool {
    let mut now = on;
    ui.add_enabled_ui(free, |ui| design::tick(ui, p, &mut now, name));
    now != on
}
/// Words in boxes, the chosen one printed in reverse. Returns the one pressed.
fn chip_row(ui: &mut Ui, options: &[(&str, bool)], free: bool, c: &Palette) -> Option<usize> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (i, (name, on)) in options.iter().enumerate() {
            let ink = if *on { c.yellow } else { c.words };
            let words = ui.painter().layout_no_wrap((*name).into(), hand(17.), ink);
            let size = words.size() + vec2(22., 13.);
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            let res = ui.interact(r, ui.id().with(("chip", name)), Sense::click());
            let kind = egui::WidgetType::RadioButton;
            res.widget_info(|| egui::WidgetInfo::selected(kind, free, *on, *name));
            let mut g = ui.painter().clone();
            if !free && !on {
                g.multiply_opacity(DISABLED);
            }
            let fill = match (*on, res.hovered() && free) {
                (true, _) => rgb(0x16130f),
                (_, true) => alpha(c.yellow, 110),
                _ => c.balloon,
            };
            g.rect(r, 0., fill, (2.5, c.ink), StrokeKind::Inside);
            g.galley(r.center() - words.size() / 2., words, ink);
            focus(ui, &res, r, c);
            if res.clicked() && free && !on {
                picked = Some(i);
            }
        }
    });
    picked
}
fn focus(ui: &Ui, res: &Response, r: Rect, c: &Palette) {
    if res.has_focus() {
        let ring = r.expand(3.);
        ui.painter()
            .rect_stroke(ring, 3., (3., c.blue), StrokeKind::Outside);
    }
}
