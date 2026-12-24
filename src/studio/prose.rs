//! Agents write in Markdown. This lays out the parts they use most:
//! headings, lists, bold, inline code, code blocks and tables. Copying a message
//! still gives the original text.
use super::*;
use egui::{FontId, TextFormat, text::LayoutJob};

/// Type and colours for a passage.
pub struct Face {
    pub body: FontId,
    pub bold: FontId,
    pub code: FontId,
    pub ink: C,
    /// Ground behind code.
    pub shade: C,
}
pub fn layout(text: &str, face: &Face, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let format = |font: &FontId, code: bool| TextFormat {
        font_id: font.clone(),
        color: face.ink,
        background: if code { face.shade } else { C::TRANSPARENT },
        ..Default::default()
    };
    let mut fenced = false;
    let mut first = true;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if !first {
            job.append("\n", 0., format(&face.body, false));
        }
        first = false;
        // Tables and drawn trees only line up in letters of one width.
        let columns = trimmed.starts_with('|') || trimmed.contains(['└', '├', '│']);
        if fenced || columns {
            job.append(line, 0., format(&face.code, true));
            continue;
        }
        let title = trimmed.trim_start_matches('#');
        if title.len() < trimmed.len() && title.starts_with(' ') {
            job.append(title.trim_start(), 0., format(&face.bold, false));
            continue;
        }
        let indent = &line[..line.len() - trimmed.len()];
        let item = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "));
        if let Some(item) = item {
            job.append(&format!("{indent}  •  "), 0., format(&face.body, false));
            inline(&mut job, item, face, &format);
        } else {
            inline(&mut job, line, face, &format);
        }
    }
    job
}
/// Bold and code within a line. A mark without its partner stays as typed.
fn inline(
    job: &mut LayoutJob,
    line: &str,
    face: &Face,
    format: &dyn Fn(&FontId, bool) -> TextFormat,
) {
    let mut rest = line;
    while !rest.is_empty() {
        let next = [("`", true), ("**", false)]
            .into_iter()
            .filter_map(|(mark, code)| Some((rest.find(mark)?, mark, code)))
            .min_by_key(|m| m.0);
        let Some((at, mark, code)) = next else { break };
        let inside = &rest[at + mark.len()..];
        let Some(end) = inside.find(mark).filter(|n| *n > 0) else {
            let past = at + mark.len();
            job.append(&rest[..past], 0., format(&face.body, false));
            rest = &rest[past..];
            continue;
        };
        if at > 0 {
            job.append(&rest[..at], 0., format(&face.body, false));
        }
        let font = if code { &face.code } else { &face.bold };
        job.append(&inside[..end], 0., format(font, code));
        rest = &inside[end + mark.len()..];
    }
    if !rest.is_empty() {
        job.append(rest, 0., format(&face.body, false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_become_type_and_lone_marks_stay() {
        let font = FontId::proportional(12.);
        let face = Face {
            body: font.clone(),
            bold: font.clone(),
            code: font,
            ink: C::BLACK,
            shade: C::GRAY,
        };
        let read = |s: &str| layout(s, &face, 300.).text;
        assert_eq!(
            read("## Result\n- **Two** passes in `a.rs`\n```\nlet x;\n```"),
            "Result\n  •  Two passes in a.rs\nlet x;"
        );
        assert_eq!(read("2 ** 3 and a ` mark"), "2 ** 3 and a ` mark");
        let table = layout("| Run | ms |\n| **A** | 268 |\nDone.", &face, 300.);
        assert_eq!(table.text, "| Run | ms |\n| **A** | 268 |\nDone.");
        let set: Vec<_> = table.sections.iter().map(|s| s.format.background).collect();
        assert_eq!(set.iter().filter(|c| **c == C::GRAY).count(), 2);
    }
}
