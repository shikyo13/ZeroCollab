//! The opened task in the comic: its owner says where it stands.
use super::{
    super::{home::Art, poses::Pose, task::Summary},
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

/// Draws the summary. Returns the room for the panel's keys.
pub fn draw(ui: &mut Ui, r: Rect, t: &Summary, art: &Art, p: Paint) -> Rect {
    let c = Palette::new(p.look);
    let caption = format!(
        "{}, {}, {}",
        t.stage,
        task_form::priority_name(t.priority),
        t.age
    );
    let mut said = format!("{}: {}", t.title, t.says);
    if t.says.is_empty() {
        said = t.title.to_owned();
    }
    if !t.after.is_empty() {
        said = format!("{said} Starts after {}.", t.after.join(", "));
    }
    let teller = Teller {
        who: t.owner,
        look: t.look,
        pose: POSES[t.lane],
        caption: &caption,
        said: &said,
        keys_beside: KEYS,
        keys_below: 0.,
    };
    told(ui, r, &teller, art, &c);
    rect(r.right() - KEYS - 12., r.top() + 12., KEYS, 32.)
}
