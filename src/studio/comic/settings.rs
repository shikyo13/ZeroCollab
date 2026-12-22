//! Settings in the comic: captioned panels with ink ticks and stamped words.
use super::{
    super::{
        files::Access,
        preferences::{Prefs, Set},
        rooms::Tab,
    },
    *,
};
use design::{alpha, rect};

const GAP: f32 = 14.;
/// Least width of a panel, and heights they may have.
const PANEL: f32 = 280.;
const TALL: (f32, f32) = (196., 250.);
/// Room between a panel's edge and its contents, and under its caption.
const PAD: f32 = 20.;
const HEAD: f32 = 50.;

pub fn draw(ui: &mut Ui, prefs: &Prefs, free: bool, p: Paint) -> Option<Set> {
    let c = Palette::new(p.look);
    let width = ui.available_width() - 4.;
    let columns = ((width + GAP) / (PANEL + GAP)).floor().clamp(1., 3.);
    let w = (width - GAP * (columns - 1.)) / columns;
    let rows = (6. / columns).ceil();
    let h = ((ui.available_height() - GAP * rows) / rows).clamp(TALL.0, TALL.1);
    let area = design::block(ui, rows * (h + GAP));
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
            area.top() + row * (h + GAP),
            w,
            h,
        );
        panel(ui.painter(), r, c.balloon, &c, |_| {});
        caption(ui.painter(), r.min, name, w, true, &c);
        let inner = Rect::from_min_max(r.min + vec2(PAD, HEAD), r.max - Vec2::splat(12.));
        let builder = egui::UiBuilder::new().max_rect(inner).id_salt(name);
        let ui = &mut ui.new_child(builder);
        ui.spacing_mut().item_spacing = vec2(9., 9.);
        let answer = match i {
            0 => at_once(ui, prefs, free, p, &c),
            1 => routine(ui, prefs, free, p, &c),
            2 => alerts(ui, prefs, free, p, &c),
            3 => files(ui, prefs, free, p, &c),
            4 => page(ui, prefs, &c),
            _ => tick(
                ui,
                prefs.motion,
                "Animated crew and page turns",
                true,
                p,
                &c,
            )
            .then_some(Set::Motion(!prefs.motion)),
        };
        set = answer.or(set);
    }
    set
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
    if tick(ui, on, &name, free && prefs.check_ins.is_some(), p, c) {
        set = Some(Set::CheckIns(!on));
    }
    if tick(
        ui,
        prefs.ready_tasks,
        "Start ready tasks by themselves",
        free,
        p,
        c,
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

/// A hand-inked box with a red tick that runs over its edge. Returns whether
/// it was pressed.
fn tick(ui: &mut Ui, on: bool, name: &str, free: bool, p: Paint, c: &Palette) -> bool {
    const BOX: f32 = 28.;
    let mut job = LayoutJob::simple(
        name.into(),
        hand(17.5),
        p.ink,
        ui.available_width() - BOX - 10.,
    );
    job.wrap.max_rows = 2;
    let words = ui.painter().layout_job(job);
    let r = design::block(ui, words.size().y.max(BOX + 4.));
    let res = ui.interact(r, ui.id().with(("tick", name)), Sense::click());
    let kind = egui::WidgetType::Checkbox;
    res.widget_info(|| egui::WidgetInfo::selected(kind, free, on, name));
    let mut g = ui.painter().clone();
    if !free {
        g.multiply_opacity(DISABLED);
    }
    let b = Rect::from_center_size(
        pos2(r.left() + BOX / 2. + 1., r.center().y),
        Vec2::splat(BOX),
    );
    let ground = if res.hovered() && free {
        alpha(c.yellow, 110)
    } else {
        C::TRANSPARENT
    };
    g.rect(b, 0., ground, (LINE_INK, c.ink), StrokeKind::Inside);
    if on {
        let at = |x: f32, y: f32| b.min + vec2(x, y) * BOX;
        let stroke = vec![at(0.12, 0.42), at(0.44, 0.9), at(1.12, -0.04)];
        g.add(Shape::line(stroke, Stroke::new(4.5_f32, c.red)));
    }
    let at = pos2(b.right() + 10., r.center().y - words.size().y / 2.);
    g.galley(at, words, p.ink);
    focus(ui, &res, r, c);
    res.clicked() && free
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
