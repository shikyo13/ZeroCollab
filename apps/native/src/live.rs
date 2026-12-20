use crate::board::field;
use serde_json::Value as V;
use std::collections::VecDeque;

#[derive(Default, Clone)]
pub struct Speech {
    pub run: String,
    pub message: String,
    pub agent: String,
    pub text: String,
    pub end: u64,
    pub draft: bool,
    pub sealed: bool,
    pub shortened: bool,
}
#[derive(Default, Clone)]
pub struct Live {
    pub people: std::collections::HashMap<String, V>,
    pub links: VecDeque<V>,
    pub speech: VecDeque<Speech>,
    pub tools: VecDeque<V>,
    pub messages: VecDeque<V>,
}

impl Live {
    pub fn person(&mut self, v: V) {
        let id = field(&v, "id");
        if id.is_empty() {
            return;
        }
        self.people.insert(id.to_owned(), v);
    }
    pub fn link(&mut self, mut v: V) -> bool {
        if field(&v, "id").is_empty() || self.links.iter().any(|e| e["id"] == v["id"]) {
            return false;
        }
        if v["kind"] == "decision_turn" {
            v["text"] = V::Null;
            v["task_title"] = V::Null;
        }
        self.links.push_front(v);
        self.links.truncate(48);
        true
    }
    pub fn say(&mut self, frame: &V, seed: bool) -> bool {
        let run = field(frame, "run");
        let id = field(frame, "message");
        if id.is_empty() || run.is_empty() {
            return true;
        }
        let end = frame["end"].as_u64().unwrap_or_default();
        let piece = field(frame, "text");
        let sealed = frame["sealed"] == true;
        let found = self
            .speech
            .iter()
            .position(|s| s.run == run && s.message == id);
        if let Some(index) = found {
            let old = &mut self.speech[index];
            if sealed {
                old.text.clear();
                old.sealed = true;
                old.end = end;
                return true;
            }
            if old.sealed || (!seed && end <= old.end) || end < old.end {
                return true;
            }
            if !seed && old.end + piece.chars().count() as u64 != end {
                return false;
            }
        }
        if !seed && !sealed && found.is_none() && piece.chars().count() as u64 != end {
            return false;
        }
        let mut voice = found
            .and_then(|i| self.speech.remove(i))
            .unwrap_or_default();
        if found.is_none() {
            voice.agent = field(frame, "agent").to_owned();
            voice.run = run.into();
            voice.message = id.into();
        }
        if seed {
            voice.text.clear();
            voice.shortened = end > piece.chars().count() as u64;
        }
        if !sealed {
            voice.text.push_str(piece);
        }
        voice.end = end;
        voice.draft = !seed || frame["draft"] == true;
        voice.sealed = sealed;
        if voice.text.len() > 240_000 {
            let n = voice.text.ceil_char_boundary(voice.text.len() - 150_000);
            voice.text.drain(..n);
            voice.shortened = true;
        }
        self.speech.push_front(voice);
        self.speech.truncate(32);
        true
    }
    pub fn end(&mut self, v: &V) {
        for s in &mut self.speech {
            if s.run == field(v, "run")
                && (v["message"].is_null() || s.message == field(v, "message"))
            {
                s.draft = false;
            }
        }
    }
    pub fn notice(&mut self, v: V) {
        self.tools.push_front(v);
        self.tools.truncate(128);
    }
    /// Native SQL snapshots are ordered and unique. Validate before changing
    /// the previous view. VecDeque can take over the incoming allocation.
    #[inline(never)]
    pub fn replace_history(&mut self, rows: Vec<V>) -> bool {
        if rows.len() > 256 {
            return false;
        }
        let mut prior = 0;
        for row in &rows {
            let Some(id) = row["id"].as_i64() else {
                return false;
            };
            if id <= prior {
                return false;
            }
            prior = id;
        }
        self.messages = rows.into();
        true
    }
    pub fn chat(&mut self, v: V) {
        if v["id"].is_null() || self.messages.iter().any(|m| v["id"] == m["id"]) {
            return;
        }
        self.messages.push_back(v);
        if self.messages.len() > 256 {
            self.messages.pop_front();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn ordered_snapshot_checks_before_replacing() {
        let mut live = Live::default();
        let rows = (1..=256)
            .map(|i| json!({"id":i,"channel":"a","text":"é"}))
            .collect::<Vec<_>>();
        assert!(live.replace_history(rows.clone()));
        let mut bad = rows.clone();
        bad[249]["id"] = json!(249);
        assert!(!live.replace_history(bad));
        assert_eq!(live.messages, rows);
        let mut reversed = rows;
        reversed.reverse();
        assert!(!live.replace_history(reversed));
        assert!(live.replace_history(vec![json!({"id":5})]));
        assert_eq!(live.messages.len(), 1);
        assert!(live.replace_history(vec![]));
        assert!(live.messages.is_empty());
    }

    #[test]
    fn snapshot_unicode_duplicate_missing_chunk_and_seal() {
        let mut live = Live::default();
        let mut f =
            json!({"run":"r","agent":"test","message":"m","end":7,"text":"😀한","draft":true});
        assert!(live.say(&f, true));
        assert!(live.say(&f, false));
        f["text"] = json!("+");
        f["end"] = json!(8);
        assert!(live.say(&f, false));
        f["end"] = json!(11);
        assert!(!live.say(&f, false));
        assert_eq!(live.speech.front().unwrap().text, "😀한+");
        f["sealed"] = json!(true);
        assert!(live.say(&f, false));
        f["sealed"] = json!(false);
        assert!(live.say(&f, true));
        assert!(live.speech.front().unwrap().text.is_empty());
    }
}
