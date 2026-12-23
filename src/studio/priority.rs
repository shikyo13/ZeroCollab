//! How pressing a task is: what each level is called and which colour shows
//! it. Change a level's name or colour here, and the values of the three
//! colours in `looks`.
use super::{C, Paint};

/// Priority of a task nobody gave one, from 1 (first) to 5.
pub const USUAL: u8 = 3;

/// The colours a priority can have, in the order `looks` lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    High,
    Medium,
    Low,
}
/// Every level from the most urgent on.
pub const LEVELS: [(&str, Grade); 5] = [
    ("Urgent", Grade::High),
    ("High", Grade::High),
    ("Normal", Grade::Medium),
    ("Low", Grade::Low),
    ("Someday", Grade::Low),
];
/// Dots beside a card's title, of which the most urgent level lights all.
pub const DOTS: usize = 3;

fn find(level: u64) -> Option<(&'static str, Grade)> {
    let place = usize::try_from(level).ok()?.checked_sub(1)?;
    LEVELS.get(place).copied()
}
/// A level as it is read: its number and what it means.
pub fn name(level: u64) -> String {
    match find(level) {
        Some((words, _)) => format!("P{level} {words}"),
        None => format!("P{level}"),
    }
}
/// How many dots a level lights.
pub fn dots(level: u64) -> usize {
    let above = usize::try_from(level.max(1) - 1).unwrap_or(DOTS);
    DOTS.saturating_sub(above)
}
impl Paint {
    /// The colour of a priority.
    pub fn priority(self, level: u64) -> C {
        let grade = find(level).map_or(Grade::Low, |(_, grade)| grade);
        self.grades[grade as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_level_has_its_words_dots_and_colour() {
        let seen: Vec<_> = (1..=5)
            .map(|n| (name(n), dots(n), find(n).unwrap().1))
            .collect();
        let want = [
            ("P1 Urgent", 3, Grade::High),
            ("P2 High", 2, Grade::High),
            ("P3 Normal", 1, Grade::Medium),
            ("P4 Low", 0, Grade::Low),
            ("P5 Someday", 0, Grade::Low),
        ]
        .map(|(words, dots, grade)| (words.to_owned(), dots, grade));
        assert_eq!(seen, want);
    }
}
