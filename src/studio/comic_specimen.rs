//! Renders every comic piece and every pose through the app's own drawing
//! code. Set ZC_NATIVE_PICTURES to a folder to save the page as
//! comic-specimen.png for a visual check.
use super::{comic::*, crew::Look, design, poses::*, *};
use eframe::egui::{Layout, Rect, UiBuilder, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};

const SIZE: Vec2 = vec2(1280., 800.);

struct Sheet {
    poses: Poses,
    fonts: bool,
}

fn draw(ctx: &egui::Context, sheet: &mut Sheet) {
    if !sheet.fonts {
        design::fonts(ctx, Style::Comic);
        sheet.fonts = true;
        // New fonts apply from the next frame on.
        ctx.request_repaint();
        return;
    }
    sheet.poses.prepare(ctx);
    let p = Palette::new(Appearance::default());
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.ground))
        .show(ctx, |ui| {
            let g = ui.painter().clone();
            let leaf = Rect::from_min_max(pos2(28., 22.), pos2(1252., 778.));
            g.rect_filled(leaf, 3., p.paper);
            curl(&g, leaf, &p);
            let rows = [leaf.top() + 24., leaf.top() + 334., leaf.bottom() - 120.];
            let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));
            let scout = Look::initial("codex");
            let lynx = Look::initial("gemini");
            let sol = Look::initial("opus");
            // Agents past the first three get a shell and a finish of their own.
            let extra = [
                "rook", "pixel", "orbit", "atlas", "curator", "quill", "nova", "luna",
            ]
            .map(Look::initial);

            let a = at(leaf.left() + 24., rows[0], 380., 290.);
            panel(&g, a, design::rgb(0xa9e6da), &p, |g| {
                halftone(g, a, design::alpha(p.ink, TONE));
                sheet.poses.draw(
                    g,
                    Pose::Type,
                    scout,
                    a.center_bottom() - vec2(70., -8.),
                    210.,
                    false,
                );
                caption(
                    g,
                    a.min - vec2(3., 3.),
                    "09:41. Fix the cache key",
                    300.,
                    false,
                    &p,
                );
                balloon(
                    g,
                    pos2(a.left() + 170., a.top() + 66.),
                    "Found it! The key skips the lock file.",
                    196.,
                    Tail::DownLeft,
                    &p,
                );
            });

            let b = at(a.right() + 14., rows[0], 420., 290.);
            panel(&g, b, p.yellow, &p, |g| {
                speed_lines(g, b, design::alpha(C::WHITE, 97));
                sheet.poses.draw(
                    g,
                    Pose::Toss,
                    lynx,
                    b.left_bottom() + vec2(100., 8.),
                    200.,
                    false,
                );
                sheet.poses.draw(
                    g,
                    Pose::Cheer,
                    sol,
                    b.right_bottom() + vec2(-100., 8.),
                    200.,
                    true,
                );
                sound_effect(
                    g,
                    pos2(b.center().x, b.top() + 52.),
                    "HANDOFF!",
                    58.,
                    p.yellow,
                    &p,
                );
            });

            let c = at(
                b.right() + 14.,
                rows[0],
                leaf.right() - 24. - b.right() - 14.,
                290.,
            );
            panel(&g, c, design::rgb(0xffc277), &p, |g| {
                halftone(g, c, design::alpha(p.ink, TONE));
                sheet.poses.draw(
                    g,
                    Pose::Puzzled,
                    sol,
                    c.center_bottom() + vec2(60., 8.),
                    210.,
                    false,
                );
                caption(g, c.min - vec2(3., 3.), "BLOCKED", 200., true, &p);
                balloon(
                    g,
                    pos2(c.left() + 18., c.top() + 62.),
                    "Which branch has the fix?",
                    170.,
                    Tail::Right,
                    &p,
                );
                stamp(
                    g,
                    c.right_top() + vec2(-58., 30.),
                    "WAITING",
                    20.,
                    p.red,
                    STAMP_TILT,
                );
            });

            let wide = Rect::from_min_max(
                pos2(leaf.left() + 24., rows[1]),
                pos2(leaf.right() - 24., rows[2] - 14.),
            );
            panel(&g, wide, p.paper, &p, |g| {
                halftone(g, wide, design::alpha(p.ink, TONE / 2));
                for (i, pose) in Pose::ALL.iter().enumerate() {
                    let x = wide.left() + 80. + i as f32 * 118.;
                    sheet
                        .poses
                        .draw(g, *pose, extra[i], pos2(x, wide.bottom() + 6.), 150., false);
                }
                caption(
                    g,
                    wide.min - vec2(3., 3.),
                    "Meanwhile: eight more agents, each in its own finish",
                    560.,
                    false,
                    &p,
                );
                let star = Rect::from_center_size(
                    pos2(wide.right() - 130., wide.center().y),
                    vec2(210., 170.),
                );
                burst(g, star, p.yellow, &p);
                design::center(
                    g,
                    star.center().x,
                    star.center().y - 12.,
                    "4.8 → 2.6 s",
                    lettering(30.),
                    p.ink,
                );
                design::center(
                    g,
                    star.center().x,
                    star.center().y + 18.,
                    "cold build",
                    hand(19.),
                    p.ink,
                );
                stamp(
                    g,
                    pos2(wide.right() - 300., wide.top() + 40.),
                    "DONE!",
                    22.,
                    p.green,
                    STAMP_TILT,
                );
            });

            let row = Rect::from_min_max(
                pos2(leaf.left() + 24., rows[2]),
                pos2(leaf.right() - 80., leaf.bottom() - 18.),
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(row)
                    .layout(Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 18.;
                    pow(ui, "APPROVE", Pow::Yellow, 28., &p);
                    pow(ui, "SEND IT BACK", Pow::Red, 22., &p);
                    pow(ui, "LOOK CLOSER", Pow::Blue, 22., &p);
                    pow(ui, "LATER", Pow::Plain, 22., &p);
                    ui.add_enabled_ui(false, |ui| pow(ui, "NOTHING WAITING", Pow::Yellow, 22., &p));
                },
            );
            // Cards on their way round, each way.
            for (x, angle) in [(950., 0.95), (1070., -0.95)] {
                let card = at(x, rows[2], 110., 96.);
                turning::turned(ui, card, angle, |ui| {
                    let g = ui.painter();
                    panel(g, card, p.caption, &p, |g| {
                        rays(g, card, card.center(), SUNBURST, design::alpha(p.red, 120));
                    });
                    let words = design::rect(card.left() + 8., card.top() + 22., 94., 52.);
                    design::text_rect(g, words, "Turning over", lettering(20.), p.ink, 2);
                });
            }
        });
}

#[test]
fn comic_pieces_and_poses_render() {
    let save = std::env::var_os("ZC_NATIVE_PICTURES").map(std::path::PathBuf::from);
    let build = Harness::builder().with_size(SIZE);
    let build = if save.is_some() { build.wgpu() } else { build };
    let mut h = build.build_state(
        draw,
        Sheet {
            poses: Poses::new(),
            fonts: false,
        },
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(25);
    while h.state().poses.ready() < Pose::ALL.len() * 3 {
        h.step();
        assert!(
            std::time::Instant::now() < deadline,
            "only {} of 24 poses decoded",
            h.state().poses.ready()
        );
        std::thread::park_timeout(std::time::Duration::from_millis(3));
    }
    h.run_steps(2);
    h.get_by_label("APPROVE");
    h.get_by_label("NOTHING WAITING");
    if let Some(dir) = save {
        h.render()
            .unwrap()
            .save(dir.join("comic-specimen.png"))
            .unwrap();
    }
}
