//! Compare selected ES modules in memory, or trusted project suites in separate
//! temporary copies. Both modes execute code as the current user.
use super::*;
use std::process::Command;
use std::time::Instant;

const DRIVER: &str = r#"
import {registerHooks} from 'node:module';
let body='';
process.stdin.setEncoding('utf8');
for await (const piece of process.stdin) body += piece;
const {sources,tests}=JSON.parse(body);
const root='zc:///';
const external=new Set(['node:test','node:assert','node:assert/strict','node:path','node:url','node:util','node:buffer','node:events']);
const files=new Map(Object.entries(sources).map(([key,v])=>[new URL(key.split('/').map(encodeURIComponent).join('/'),root).href,v]));
registerHooks({
  resolve(id,context,next){
    if(external.has(id))return next(id,context);
    if(!id.startsWith('./') && !id.startsWith('../') && !id.startsWith(root))throw Error('Use relative imports or supported built-ins');
    const url=new URL(id,context.parentURL||root).href;
    if(!files.has(url))throw Error('Select the missing module '+url);
    return {url,shortCircuit:true};
  },
  load(url,context,next){
    if(external.has(url))return next(url,context);
    if(!files.has(url))throw Error('Unknown module');
    return {format:'module',source:files.get(url),shortCircuit:true};
  }
});
for(const path of tests) await import(root+path.split('/').map(encodeURIComponent).join('/'));
"#;

fn summary(status: bool, stdout: &str, stderr: &str, elapsed: u128) -> V {
    let count = |name: &str| {
        let key = format!("# {name} ");
        let mut matches = stdout.lines().filter_map(|line| line.strip_prefix(&key));
        let n = matches.next()?.parse::<u32>().ok()?;
        matches.next().is_none().then_some(n)
    };
    let total = count("tests");
    let pass = count("pass");
    let failed = count("fail");
    let ok = status
        && total.is_some_and(|n| n > 0)
        && pass == total
        && failed == Some(0)
        && ["cancelled", "skipped", "todo"]
            .iter()
            .all(|key| count(key) == Some(0));
    let clean = |s: &str| {
        s.chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .take(3600)
            .collect::<String>()
    };
    json!({"passed":ok,"tests":total,"pass":pass,"fail":failed,"exit_ok":status,
        "ms":elapsed,"log":clean(stdout),"error":clean(stderr)})
}
fn compare(files: &[V], stop: &AtomicBool) -> Result<V> {
    let tests = files
        .iter()
        .filter_map(|f| {
            let path = text(f, "path");
            (path.ends_with(".test.mjs") && f["editable"] == false && f["source"] == f["candidate"])
                .then_some(path)
        })
        .collect::<Vec<_>>();
    ensure!(
        !tests.is_empty(),
        "Select at least one read-only .test.mjs file"
    );
    let node = PathBuf::from(std::env::var_os("ProgramFiles").context("Missing Program Files")?)
        .join("nodejs/node.exe");
    ensure!(
        node.is_file(),
        "Install Node.js 22.15 or later in Program Files"
    );
    let execute = |key: &str| -> Result<V> {
        let start = Instant::now();
        let sources = files
            .iter()
            .filter(|f| text(f, "path").ends_with(".mjs"))
            .map(|f| (text(f, "path"), f[key].as_str().unwrap_or_default()))
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut cmd = Command::new(&node);
        cmd.env_clear();
        for key in ["SYSTEMROOT", "WINDIR"] {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        cmd.args([
            "--permission",
            "--max-old-space-size=96",
            "--input-type=module",
            "--test-reporter=tap",
            "-e",
            DRIVER,
        ]);
        let data = serde_json::to_vec(&json!({"sources":sources,"tests":tests}))?;
        let out = crate::runner::run(cmd, data, stop, Duration::from_secs(8))?;
        Ok(summary(
            out.status.success(),
            &String::from_utf8_lossy(&out.stdout),
            &String::from_utf8_lossy(&out.stderr),
            start.elapsed().as_millis(),
        ))
    };
    let before = execute("source")?;
    let after = execute("candidate")?;
    let comparable =
        before["tests"].as_u64().is_some_and(|n| n > 0) && before["tests"] == after["tests"];
    Ok(json!({"before":before,"after":after,"comparable":comparable,"entries":tests}))
}

// Whole-project runs are restricted to explicit local actions. Project code
// runs as the user. Each half gets a unique copy, process tree and lifetime.
fn project(root: &str, base: &str, files: &[V], suite: &str, stop: &AtomicBool) -> Result<V> {
    let mut git = files::Git::open(root)?;
    let mut run = |key: &str| -> Result<V> {
        ensure!(!stop.load(Ordering::Acquire), "Tests stopped");
        let temp = tempfile::Builder::new().prefix("zc-check-").tempdir()?;
        let checkout = git.checkout(base, temp.path(), files, key)?;
        let mut cmd = match suite {
            "python" => {
                let mut c = Command::new("python");
                c.args(["-I", "-B", "-m", "unittest", "discover", "-v"]);
                c
            }
            "node" => {
                let exe = PathBuf::from(
                    std::env::var_os("ProgramFiles").context("Missing Program Files")?,
                )
                .join("nodejs/node.exe");
                let mut c = Command::new(exe);
                c.args(["--test", "--test-reporter=tap"]);
                c
            }
            "cargo" => {
                let mut c = Command::new("cargo");
                c.args(["test", "--locked", "--offline", "--workspace"]);
                c.env("CARGO_TARGET_DIR", temp.path().join("target"));
                c
            }
            _ => bail!("Choose a supported test suite"),
        };
        for (k, _) in std::env::vars_os() {
            if !matches!(
                k.to_string_lossy().to_ascii_uppercase().as_str(),
                "PATH"
                    | "PATHEXT"
                    | "SYSTEMROOT"
                    | "WINDIR"
                    | "USERPROFILE"
                    | "TEMP"
                    | "TMP"
                    | "COMSPEC"
                    | "PROGRAMFILES"
                    | "PROGRAMFILES(X86)"
                    | "LOCALAPPDATA"
                    | "CARGO_HOME"
                    | "RUSTUP_HOME"
                    | "HOME"
                    | "LIB"
                    | "INCLUDE"
            ) {
                cmd.env_remove(k);
            }
        }
        let start = Instant::now();
        let out = crate::runner::run_in(cmd, vec![], stop, Duration::from_secs(180), &checkout)?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let mut v = summary(
            out.status.success(),
            &stdout,
            &stderr,
            start.elapsed().as_millis(),
        );
        if suite == "python" {
            let n = stderr.lines().rev().find_map(|s| {
                s.strip_prefix("Ran ")?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            });
            let count = stderr
                .lines()
                .filter(|line| line.ends_with(" ... ok"))
                .count() as u64;
            v["tests"] = json!(n);
            v["pass"] = json!(count);
            v["passed"] = json!(
                out.status.success()
                    && n == Some(count)
                    && count > 0
                    && stderr.trim().ends_with("OK")
            );
        } else if suite == "cargo" {
            let mut pass = 0u64;
            let mut total = 0u64;
            for line in stdout.lines().filter(|l| l.starts_with("test result: ")) {
                let mut parts = line.split_whitespace().skip(3);
                let passed = parts
                    .next()
                    .context("Missing passed count")?
                    .parse::<u64>()?;
                let failed = parts
                    .nth(1)
                    .context("Missing failed count")?
                    .parse::<u64>()?;
                let ignored = parts
                    .nth(1)
                    .context("Missing ignored count")?
                    .parse::<u64>()?;
                pass = pass.saturating_add(passed);
                total = total
                    .saturating_add(passed)
                    .saturating_add(failed)
                    .saturating_add(ignored);
            }
            v["pass"] = json!(pass);
            v["tests"] = json!(total);
            v["passed"] = json!(out.status.success() && total > 0 && pass == total);
        }
        temp.close()
            .context("Could not release the temporary test checkout")?;
        Ok(v)
    };
    let before = run("source")?;
    let after = run("candidate")?;
    let comparable =
        before["tests"].as_u64().is_some_and(|n| n > 0) && before["tests"] == after["tests"];
    Ok(json!({"before":before,"after":after,"comparable":comparable,"suite":suite,"base":base}))
}

pub(super) struct Pending {
    query: V,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<Result<V>>>,
}
impl Pending {
    pub(super) fn start(room: &Room, input: &V) -> Result<Self> {
        ensure!(
            input["trusted"] == true
                && input["op"] == "review"
                && input["rev"] == room.data.revision()?,
            "Confirm the current review to run tests"
        );
        let review = room.file_query(input)?;
        ensure!(
            review["fingerprint"] == input["file_hash"],
            "The proposed code changed. Review it again."
        );
        let files = review["versions"]
            .as_array()
            .context("No selected files")?
            .clone();
        let suite = text(input, "suite").to_owned();
        let root = text(&review, "root").to_owned();
        let base = text(&review, "base").to_owned();
        ensure!(
            room.repository()? == root && config(&room.data.db)?["access"] != "browse",
            "Link the reviewed project and allow proposals first"
        );
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let handle = thread::Builder::new()
            .name("zc-compare".into())
            .spawn(move || {
                if suite.is_empty() || suite == "modules" {
                    compare(&files, &cancel)
                } else {
                    project(&root, &base, &files, &suite, &cancel)
                }
            })?;
        Ok(Self {
            query: input.clone(),
            stop,
            handle: Some(handle),
        })
    }
    pub(super) fn ready(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| h.is_finished())
    }
    pub(super) fn finish(mut self, room: &Room) -> Result<V> {
        let mut v = room.file_query(&self.query)?;
        ensure!(
            v["fingerprint"] == self.query["file_hash"],
            "Discarded checks on superseded code"
        );
        let data = self
            .handle
            .take()
            .context("No check")?
            .join()
            .map_err(|_| anyhow::anyhow!("Check stopped"))??;
        room.data.db.execute(
            "INSERT OR REPLACE INTO file_checks(task,fingerprint,result) VALUES(?1,?2,?3)",
            params![text(&v, "task"), text(&v, "fingerprint"), data.to_string()],
        )?;
        v["tests"] = data;
        Ok(v)
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Uses the locally installed Python interpreter"]
    fn python_checks_use_unshared_dependencies_and_never_the_worktree() -> Result<()> {
        use std::process::Command;
        let dir = tempfile::tempdir()?;
        let path = dir.path().to_str().unwrap();
        let git = |args: &[&str]| -> Result<()> {
            ensure!(
                Command::new("git")
                    .current_dir(dir.path())
                    .args(args)
                    .output()?
                    .status
                    .success(),
                "git fixture"
            );
            Ok(())
        };
        git(&["init", "-q"])?;
        let old = "def add(a,b):return a-b\n";
        for (name, body) in [
            ("calc.py", old),
            ("data.py", "expected=5\n"),
            (
                "test_calc.py",
                "import unittest,calc,data\nclass Tests(unittest.TestCase):\n def test_add(self):self.assertEqual(calc.add(3,2),data.expected)\n",
            ),
        ] {
            fs::write(dir.path().join(name), body)?;
        }
        git(&["add", "--all"])?;
        git(&[
            "-c",
            "user.name=Trial",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "source",
        ])?;
        fs::write(dir.path().join("data.py"), "dirty")?;
        let head = files::Git::open(path)?.head()?;
        let files =
            vec![json!({"path":"calc.py","source":old,"candidate":"def add(a,b):return a+b\n"})];
        let v = project(path, &head, &files, "python", &AtomicBool::new(false))?;
        ensure!(
            v["before"]["passed"] == false
                && v["after"]["passed"] == true
                && v["comparable"] == true,
            "{v}"
        );
        ensure!(
            fs::read_to_string(dir.path().join("data.py"))? == "dirty"
                && fs::read_to_string(dir.path().join("calc.py"))? == old,
            "checkout changed"
        );
        Ok(())
    }
    #[test]
    fn incomplete_or_skipped_checks_are_not_success() {
        let tap = "# tests 1\n# pass 1\n# fail 0\n# skipped 0\n# cancelled 0\n# todo 0\n";
        assert_eq!(summary(true, tap, "", 1)["passed"], true);
        assert_eq!(summary(false, tap, "", 1)["passed"], false);
        for bad in [
            String::new(),
            tap.repeat(2),
            tap.replace('1', "0"),
            tap.replace("skipped 0", "skipped 1"),
            tap.replace("pass 1", "pass 0"),
        ] {
            assert_eq!(summary(true, &bad, "", 1)["passed"], false);
        }
    }
    #[test]
    #[ignore = "Requires local Node.js and actual child processes"]
    fn locked_tests_compare_exact_in_memory_modules() -> Result<()> {
        let test = "import test from 'node:test';import assert from 'node:assert/strict';import {add} from '../src/plus.mjs';test('sum',()=>assert.equal(add(1,2),3));";
        let mut files = vec![
            json!({"path":"src/plus.mjs","source":"export const add=(a,b)=>a-b","candidate":"export const add=(a,b)=>a+b","editable":true}),
            json!({"path":"tests/add.test.mjs","source":test,"candidate":test,"editable":false}),
        ];
        let stop = AtomicBool::new(false);
        let output = compare(&files, &stop)?;
        assert_eq!(output["before"]["fail"], 1, "{output}");
        assert_eq!(output["after"]["passed"], true, "{output}");
        assert_eq!(output["comparable"], true);
        files[1]["editable"] = json!(true);
        assert!(compare(&files, &stop).is_err());
        files[1]["editable"] = json!(false);
        stop.store(true, Ordering::Release);
        assert!(compare(&files, &stop).is_err());
        Ok(())
    }
}
