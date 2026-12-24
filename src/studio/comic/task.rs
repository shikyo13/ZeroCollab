//! The opened task in the comic: its owner says where it stands.
use super::{
    super::{home::Art, poses::Pose, task::Summary},
    speech::Teller,
    *,
};
use design::rect;

/// Room at the top right for the panel's keys.
const KEYS: f32 = 214.;
/// The pose for a task in each column of the board.
const POSES: [Pose; 5] = [
    Pose::Read,
    Pose::Type,
    Pose::Puzzled,
    Pose::Check,
    Pose::Cheer,
];

/// The title, what is to say about the task, and what it waits for.
fn said(t: &Summary) -> String {
    let after = match t.after.as_slice() {
        [] => String::new(),
        titles => format!("Starts after {}.", titles.join(", ")),
    };
    // A text of several lines starts under its title.
    if t.says.trim().contains('\n') {
        let lines = [&format!("# {}", t.title), after.as_str(), t.says];
        let lines = lines.into_iter().filter(|line| !line.is_empty());
        return lines.collect::<Vec<_>>().join("\n");
    }
    let mut said = t.title.to_owned();
    if !t.says.is_empty() {
        said = format!("{said}: {}", t.says);
    }
    if !after.is_empty() {
        said = format!("{said} {after}");
    }
    said
}
fn teller<'a>(t: &'a Summary, usual: f32) -> Teller<'a> {
    Teller {
        who: t.owner,
        look: t.look,
        pose: POSES[t.lane],
        caption: format!("{}, {}, {}", t.stage, priority::name(t.priority), t.age),
        said: said(t),
        id: egui::Id::new(("task", t.id)),
        usual,
        keys_beside: KEYS,
        keys_below: 0.,
    }
}
/// Height of a panel of `width` that shows every word, where one of a `usual`
/// height is enough for most tasks.
pub fn height(g: &Painter, width: f32, usual: f32, t: &Summary, p: Paint) -> f32 {
    teller(t, usual).height(g, width, &Palette::new(p.look))
}
/// Draws the summary. Returns the room for the panel's keys.
pub fn draw(ui: &mut Ui, r: Rect, usual: f32, t: &Summary, art: &Art, p: Paint) -> Rect {
    teller(t, usual).tell(ui, r, art, &Palette::new(p.look));
    rect(r.right() - KEYS - 12., r.top() + 12., KEYS, 32.)
}
