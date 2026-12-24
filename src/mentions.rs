//! Chat and its composer use the same addresses so the displayed recipients
//! agree with the turns created by a send.
use serde_json::Value as V;

fn handle(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
}

fn start(text: &str, at: usize) -> bool {
    text[..at]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '_' | '-' | '.' | '@' | '+' | '\\'))
}

pub(crate) fn choices(agents: &V) -> Vec<&str> {
    let mut names: Vec<_> = agents
        .as_object()
        .into_iter()
        .flat_map(|a| a.iter())
        .filter(|(_, v)| v["archived"] != true)
        .map(|(k, _)| k.as_str())
        .collect();
    let profile = &agents["gemini"];
    if !names.contains(&"neon")
        && names.contains(&"gemini")
        && profile["engine"] == "gemini"
        && crate::providers::profile_model(profile).is_ok_and(|v| v.contains("neon"))
    {
        names.push("neon");
    }
    // On an empty team there is nobody to call.
    if !names.is_empty() {
        names.extend(["manager", "all"]);
    }
    names
}

pub(crate) fn addresses<'a>(agents: &'a V, msg: &'a str, route: &'a str) -> Vec<&'a str> {
    let names = choices(agents);
    let mut found = Vec::new();
    for (i, _) in msg.match_indices('@').filter(|(i, _)| start(msg, *i)) {
        let raw = msg[i + 1..]
            .split(|c| !handle(c))
            .next()
            .unwrap_or_default()
            .trim_end_matches('.');
        let Some(mut name) = names.iter().copied().find(|n| n.eq_ignore_ascii_case(raw)) else {
            if i == 0 && !raw.is_empty() {
                found.push(raw);
            }
            continue;
        };
        if name == "all" {
            return vec!["all"];
        }
        if name == "neon" && agents.get("neon").is_none() {
            name = "gemini";
        }
        if !found.contains(&name) {
            found.push(name);
        }
    }
    if found.is_empty() && !route.is_empty() {
        found.push(route);
    }
    found
}

pub(crate) fn fragment(msg: &str, cursor: usize) -> Option<(std::ops::Range<usize>, &str)> {
    let pos = msg.char_indices().nth(cursor).map_or(msg.len(), |(n, _)| n);
    let at = msg[..pos].rfind('@')?;
    let typed = &msg[at + 1..pos];
    if !start(msg, at) || !typed.chars().all(handle) {
        return None;
    }
    let end = msg[pos..]
        .find(|c| !handle(c))
        .map_or(msg.len(), |n| pos + n);
    Some((at..end, typed))
}
