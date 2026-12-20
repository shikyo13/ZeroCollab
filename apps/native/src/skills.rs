//! Only a reviewed text snapshot can enter a turn. No host paths, hooks,
//! provider-specific configuration, or mutable links are part of the grant.
use crate::providers::digest;
use anyhow::{Context, Result, ensure};
use serde_json::{Value as V, json};
pub(crate) const PHASES: [(&str, &str); 5] = [
    ("review", "Review"),
    ("delegate", "Planning"),
    ("deliver", "Delivery & fixes"),
    ("answer", "Discussion"),
    ("all", "Every turn"),
];
macro_rules! library {
    ($($name:literal),*) => { &[$(($name,include_str!(concat!("../../../agent-skills/",$name,"/SKILL.md")))),*] }
}
pub(crate) const BUILTINS: &[(&str, &str)] = library!(
    "room-review",
    "engineering-standards",
    "room-board-flow",
    "room-intake",
    "room-retro",
    "wait-what",
    "backend-donor-series",
    "pm-release-cycle",
    "room-release"
);

pub(crate) fn read(path: &str) -> Result<String> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    ensure!(file.metadata()?.is_file(), "Select a regular skill file");
    let mut source = String::new();
    file.take(65537).read_to_string(&mut source)?;
    snapshot(&source, "review")?;
    Ok(source)
}

pub(crate) fn snapshot(source: &str, phase: &str) -> Result<V> {
    ensure!(
        source.len() <= 65536 && !source.contains('\0'),
        "Choose a text skill up to 64 KiB"
    );
    let src = source.replace("\r\n", "\n");
    let (header, body) = src
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n"))
        .context("Expected a SKILL.md header and body")?;
    let field = |key: &str| -> Result<&str> {
        let mut values = header
            .lines()
            .filter_map(|s| s.strip_prefix(key))
            .map(str::trim);
        let v = values
            .next()
            .context("Include name, version and description")?;
        ensure!(
            values.next().is_none() && !v.is_empty(),
            "Missing or repeated skill field"
        );
        Ok(v)
    };
    let name = field("name:")?;
    let version = field("version:")?;
    let use_when = field("description:")?;
    ensure!(
        name.len() <= 64
            && name.as_bytes()[0].is_ascii_lowercase()
            && name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'),
        "Use a lowercase skill name"
    );
    ensure!(
        version.len() <= 64
            && use_when.chars().count() <= 240
            && !body.trim().is_empty()
            && body.chars().count() <= 16000,
        "Empty skill or excessive length"
    );
    ensure!(
        PHASES.iter().any(|(p, _)| *p == phase),
        "Unknown skill scope"
    );
    Ok(
        json!({"name":name,"version":version,"description":use_when,"phase":phase,"sha256":digest(&src),"source":src}),
    )
}

pub(crate) fn change(member: &mut V, grant: &V) -> Result<()> {
    let phase = grant["phase"].as_str().context("Missing scope")?;
    let mut list = member["skills"].as_array().cloned().unwrap_or_default();
    let name = grant["name"].as_str().context("Missing skill")?;
    let at = list.iter().position(|s| s["name"] == name);
    let previous = at.map(|i| &list[i]["sha256"]).unwrap_or(&V::Null);
    ensure!(
        previous == &grant["previous"],
        "Approval changed. Review the current version."
    );
    if grant["remove"] == true {
        let i = at.context("No matching approval")?;
        ensure!(list[i]["phase"] == phase, "Scope has changed");
        list.remove(i);
    } else {
        let item = snapshot(
            grant["source"].as_str().context("Missing skill text")?,
            phase,
        )?;
        ensure!(
            item["name"] == name && item["sha256"] == grant["sha256"],
            "Skill changed before approval"
        );
        if let Some(i) = at {
            list[i] = item;
        } else {
            list.push(item);
        }
        ensure!(
            list.len() <= 8
                && list
                    .iter()
                    .map(|v| v["source"].as_str().map_or(0, str::len))
                    .sum::<usize>()
                    <= 65536,
            "Allow up to eight skills and 64 KiB per teammate"
        );
    }
    member["skills"] = V::Array(list);
    Ok(())
}

pub(crate) fn for_turn(member: &V, phase: &str) -> Result<(String, V)> {
    let mut text = String::new();
    let mut pins = vec![];
    for s in member["skills"].as_array().into_iter().flatten() {
        let scope = s["phase"].as_str().context("Missing skill scope")?;
        if scope != "all" && scope != phase && !(scope == "deliver" && phase == "correct") {
            continue;
        }
        let source = s["source"].as_str().context("Missing skill text")?;
        ensure!(
            s == &snapshot(source, scope)?,
            "Skill approval differs from the stored text"
        );
        text.push_str("\nApproved practice for this phase. Apply only where relevant. The required reply format, available tools and task constraints take precedence.\n");
        text.push_str(source);
        text.push('\n');
        pins.push(
            json!({"name":s["name"],"version":s["version"],"sha256":s["sha256"],"phase":scope}),
        );
    }
    Ok((text, V::Array(pins)))
}

#[test]
fn pin_scope_replace_and_revoke() {
    for (name, s) in BUILTINS {
        assert_eq!(snapshot(s, "review").unwrap()["name"], *name);
    }
    let mut v = json!({});
    let mut s = snapshot(BUILTINS[0].1, "review").unwrap();
    change(&mut v, &s).unwrap();
    assert!(for_turn(&v, "delegate").unwrap().0.is_empty());
    assert_eq!(for_turn(&v, "review").unwrap().1[0]["sha256"], s["sha256"]);
    let mut swapped = v.clone();
    swapped["skills"][0]["source"] = json!(BUILTINS[1].1);
    assert!(for_turn(&swapped, "review").is_err());
    let mut updated = snapshot(&format!("{}\nNew text", BUILTINS[0].1), "deliver").unwrap();
    assert!(change(&mut v, &updated).is_err());
    updated["previous"] = s["sha256"].clone();
    change(&mut v, &updated).unwrap();
    assert!(for_turn(&v, "correct").unwrap().0.contains("New text"));
    s["remove"] = json!(true);
    s["previous"] = s["sha256"].clone();
    assert!(change(&mut v, &s).is_err());
    updated["previous"] = updated["sha256"].clone();
    updated["remove"] = json!(true);
    change(&mut v, &updated).unwrap();
    assert!(for_turn(&v, "correct").unwrap().0.is_empty());
}
