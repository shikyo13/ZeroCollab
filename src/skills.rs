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
    ($($name:literal),*) => { &[$(($name,include_str!(concat!("../agent-skills/",$name,"/SKILL.md")))),*] }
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
    let mut file = std::fs::File::open(path)?;
    ensure!(file.metadata()?.is_file(), "Select a regular skill file");
    let mut source = String::new();
    file.read_to_string(&mut source)?;
    snapshot(&source, "review")?;
    Ok(source)
}

pub(crate) fn snapshot(source: &str, phase: &str) -> Result<V> {
    ensure!(!source.contains('\0'), "Choose a text skill");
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
        let v = values.next().context("Include name and description")?;
        ensure!(
            values.next().is_none() && !v.is_empty(),
            "Missing or repeated skill field"
        );
        Ok(v)
    };
    let name = field("name:")?;
    let version = if header.lines().any(|l| l.starts_with("version:")) {
        field("version:")?
    } else {
        "unversioned"
    };
    let use_when = field("description:")?;

    ensure!(!body.trim().is_empty(), "Empty skill");
    ensure!(
        PHASES.iter().any(|(p, _)| *p == phase),
        "Unknown skill scope"
    );
    Ok(
        json!({"name":name,"version":version,"description":use_when,"phase":phase,"sha256":digest(&src),"scope_hash":digest(&format!("{phase}\0{src}")),"source":src}),
    )
}

// Upgrade prior source-only approvals once. Validate all stored fields
// before preserving the phase recorded by the old client.
pub(crate) fn migrate_scopes(c: &mut V) {
    for member in c["agents"]
        .as_object_mut()
        .into_iter()
        .flat_map(|m| m.values_mut())
    {
        for skill in member
            .get_mut("skills")
            .and_then(V::as_array_mut)
            .into_iter()
            .flatten()
        {
            if skill.get("scope_hash").is_none()
                && let (Some(src), Some(phase)) =
                    (skill["source"].as_str(), skill["phase"].as_str())
                && let Ok(mut expected) = snapshot(src, phase)
                && let Some(hash) = expected
                    .as_object_mut()
                    .and_then(|o| o.remove("scope_hash"))
                && *skill == expected
            {
                skill["scope_hash"] = hash;
            }
        }
    }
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
            item["name"] == name
                && item["sha256"] == grant["sha256"]
                && item["scope_hash"] == grant["scope_hash"],
            "Skill changed before approval"
        );
        if let Some(i) = at {
            list[i] = item;
        } else {
            list.push(item);
        }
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
    assert_eq!(
        snapshot(
            "---\nname: Evidence_notes\ndescription: Compare checks\n---\nInspect the raw results.",
            "review"
        )
        .unwrap()["version"],
        "unversioned"
    );
    let mut v = json!({});
    let mut s = snapshot(BUILTINS[0].1, "review").unwrap();
    change(&mut v, &s).unwrap();
    assert!(for_turn(&v, "delegate").unwrap().0.is_empty());
    assert_eq!(for_turn(&v, "review").unwrap().1[0]["sha256"], s["sha256"]);
    let mut widened = v.clone();
    widened["skills"][0]["phase"] = json!("all");
    assert!(for_turn(&widened, "answer").is_err());
    let mut altered = s.clone();
    altered["phase"] = json!("all");
    assert!(change(&mut json!({}), &altered).is_err());
    let mut old = json!({"agents":{"a":v}});
    old["agents"]["a"]["skills"][0]
        .as_object_mut()
        .unwrap()
        .remove("scope_hash");
    migrate_scopes(&mut old);
    assert_eq!(old["agents"]["a"], v);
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
