//! The application owns compilation, the oracle and the working copy.
//! Provider traffic never contains the held-back cases or executable arguments.
use crate::{
    providers::{digest, field},
    runner,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

const LIMIT: usize = 4096;
const ABI: &str = r#"
#[unsafe(no_mangle)]
pub static mut ZC_DATA: [i32;4096]=[0;4096];
#[unsafe(no_mangle)]
pub extern "C" fn zc_eval(n:usize)->i64 {
    assert!(n<=4096);
    // SAFETY: ZC_DATA is a static allocation, n is checked. The single-threaded
    // host copies input before entry, and no imports can reenter the instance.
    let input=unsafe{std::slice::from_raw_parts((&raw const ZC_DATA).cast::<i32>(),n)};
    submission::solve(input)
}
"#;

// Fixed V8 binding only. No source interpolation. The VM host owns the inputs
// and the comparison. Each independent check gets a fresh instance.
const DRIVER: &str = r#"
const fs = require('node:fs');
const request=JSON.parse(fs.readFileSync(0,'utf8'));
const mod=new WebAssembly.Module(Buffer.from(request.wasm,'base64'));
if(WebAssembly.Module.imports(mod).length) throw Error('Imports refused');
function check(input, n) {
 const api=new WebAssembly.Instance(mod,{}).exports;
 new Int32Array(api.memory.buffer,Number(api.ZC_DATA.value),input.length).set(input);
 const answer=api.zc_eval(input.length);
 if(n===0) return String(answer);
 const start=process.hrtime.bigint();
 for(let i=0;i<n;i++) if(api.zc_eval(input.length)!==answer) throw Error('Unstable answer');
 return [String(answer),Number(process.hrtime.bigint()-start)];
}
const values=request.inputs.map(x=>check(x,0));
const probes=request.probes.map(x=>check(x,64));
console.log(JSON.stringify({values,probes,node:process.version}));
"#;

fn local() -> Result<PathBuf> {
    let path =
        PathBuf::from(env::var_os("LOCALAPPDATA").context("The lab requires a Windows guest")?);
    ensure!(path.is_absolute(), "Missing local application directory");
    Ok(path.join("ZeroCollab-Native"))
}
fn plain(path: &Path) -> Result<()> {
    for part in path.ancestors() {
        let meta =
            fs::symlink_metadata(part).with_context(|| format!("Missing {}", part.display()))?;
        ensure!(!meta.is_symlink(), "Links are not allowed in a lab");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                meta.file_attributes() & 0x400 == 0,
                "Lab paths cannot contain reparse points"
            );
        }
    }
    Ok(())
}
fn read(path: &Path, max: u64) -> Result<Vec<u8>> {
    plain(path)?;
    let f = fs::File::open(path)?;
    let meta = f.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= max,
        "Not a bounded regular lab file"
    );
    let mut data = Vec::with_capacity(meta.len() as usize + 1);
    f.take(max + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 == meta.len(),
        "Lab file changed during read"
    );
    Ok(data)
}

pub fn folder(name: &str) -> Result<PathBuf> {
    ensure!(
        (1..=42).contains(&name.len())
            && name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            && !matches!(name, "con" | "prn" | "aux" | "nul")
            && !(name.len() == 4
                && (name.starts_with("com") || name.starts_with("lpt"))
                && name.as_bytes()[3].is_ascii_digit()),
        "Choose a project folder with lowercase letters, digits or hyphens"
    );
    Ok(local()?.join("Labs").join(name))
}
fn load(name: &str) -> Result<V> {
    let dir = folder(name)?;
    plain(&dir)?;
    let source = String::from_utf8(read(&dir.join("solution.rs"), 5600)?)?;
    let cases: V = serde_json::from_slice(&read(&dir.join("cases.json"), 6000)?)?;
    let private: V = serde_json::from_slice(&read(&dir.join("holdout.json"), 64000)?)?;
    check_source(&source)?;
    cases_ok(&cases, 48)?;
    cases_ok(&private, 512)?;
    Ok(json!({"project":name,"source":source,"cases":cases,"private":private}))
}
pub fn start(name: &str, stop: &AtomicBool) -> Result<V> {
    let mut data = load(name)?;
    data["baseline"] = execute(&data, &[], stop)?;
    Ok(data)
}
pub fn check_source(s: &str) -> Result<()> {
    // No external modules, attributes, macro invocations or FFI. Strict ASCII
    // also makes the identifier and punctuation checks independent of NFC.
    ensure!(
        !s.trim().is_empty()
            && s.len() <= 5600
            && s.is_ascii()
            && !s.contains(['#', '$', '\0'])
            && !s.replace("!=", "").contains('!')
            && !s
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|w| matches!(
                    w,
                    "mod"
                        | "extern"
                        | "unsafe"
                        | "include"
                        | "include_bytes"
                        | "include_str"
                        | "env"
                        | "option_env"
                        | "macro_rules"
                )),
        "Use plain safe ASCII Rust with no macros, mod, extern, attributes or unsafe"
    );
    Ok(())
}
fn array(x: &V) -> Result<&[V]> {
    Ok(x.as_array().context("Expected array")?)
}
fn input(x: &V) -> Result<&[V]> {
    let a = array(x)?;
    ensure!(
        a.len() <= LIMIT
            && a.iter()
                .all(|v| v.as_i64().is_some_and(|i| i32::try_from(i).is_ok())),
        "Use at most 4096 signed i32 values"
    );
    Ok(a)
}
pub fn cases_ok(rows: &V, max: usize) -> Result<()> {
    let rows = array(rows)?;
    ensure!(
        !rows.is_empty() && rows.len() <= max,
        "Unexpected test count"
    );
    for row in rows {
        ensure!(
            array(row)?.len() == 2 && row[1].is_i64(),
            "Use pairs [input array, expected i64]"
        );
        input(&row[0])?;
    }
    Ok(())
}
pub fn probes(p: &V) -> Result<Vec<V>> {
    ensure!(
        array(p)?.len() == 3 && p.to_string().len() <= 900,
        "Use probe [prefix,block,copies]"
    );
    let prefix = input(&p[0])?;
    let block = input(&p[1])?;
    let copies = p[2].as_u64().context("Missing repeat count")?;
    ensure!(
        !block.is_empty()
            && (2..=1024).contains(&copies)
            && prefix.len() + block.len() * copies as usize <= LIMIT,
        "Probe exceeds 4096 elements"
    );
    Ok([1, copies as usize]
        .into_iter()
        .map(|n| {
            let mut v = Vec::with_capacity(prefix.len() + block.len() * n);
            v.extend_from_slice(prefix);
            for _ in 0..n {
                v.extend_from_slice(block);
            }
            V::Array(v)
        })
        .collect())
}

fn command(program: &Path) -> Result<Command> {
    plain(program)?;
    let mut cmd = Command::new(program);
    cmd.env_clear();
    for key in ["SYSTEMROOT", "WINDIR", "TEMP", "TMP"] {
        if let Some(v) = env::var_os(key) {
            cmd.env(key, v);
        }
    }
    Ok(cmd)
}

pub fn execute(data: &V, probe: &[V], stop: &AtomicBool) -> Result<V> {
    let source = field(data, "source")?;
    check_source(source)?;
    let tools = local()?.join("Toolchains/rust-wasm");
    let compiler = tools.join("bin/rustc.exe");
    let linker = tools.join("lib/rustlib/x86_64-pc-windows-msvc/bin/rust-lld.exe");
    plain(&linker)?;
    let node = PathBuf::from(env::var_os("ProgramFiles").context("Missing Program Files")?)
        .join("nodejs/node.exe");
    let out = tempfile::Builder::new().prefix("zc-wasm-").tempdir()?;
    plain(out.path())?;
    let wasm = out.path().join("solution.wasm");
    let mut rust = command(&compiler)?;
    rust.args([
        "--crate-name",
        "zc_candidate",
        "--edition=2024",
        "--target=wasm32-unknown-unknown",
        "--crate-type=cdylib",
        "-Copt-level=2",
        "-Cpanic=abort",
        "-Coverflow-checks=yes",
        "-Clink-arg=--max-memory=33554432",
        "-Cstrip=symbols",
        "--sysroot",
    ])
    .arg(&tools)
    .arg("-C")
    .arg(format!("linker={}", linker.display()))
    .arg("-o")
    .arg(&wasm)
    .arg("-");
    let start = Instant::now();
    let unit = format!("mod submission {{\n#![forbid(unsafe_code)]\n{source}\n}}\n{ABI}");
    let build = runner::run(rust, unit.into_bytes(), stop, Duration::from_secs(14))?;
    let build_ms = start.elapsed().as_millis();
    let mut evidence = json!({"source_hash":digest(source),"build_ms":build_ms});
    if !build.status.success() {
        evidence["error"] = json!(
            String::from_utf8_lossy(&build.stderr)
                .lines()
                .filter(|s| !s.contains('\\') && !s.contains(":/"))
                .take(12)
                .collect::<Vec<_>>()
                .join("\n")
                .chars()
                .take(850)
                .collect::<String>()
        );
        return Ok(evidence);
    }
    let bytes = read(&wasm, 2 << 20)?;
    evidence["wasm_hash"] = json!(format!("{:x}", Sha256::digest(&bytes)));
    let inputs: Vec<_> = array(&data["cases"])?
        .iter()
        .chain(array(&data["private"])?)
        .map(|r| &r[0])
        .collect();
    let request =
        serde_json::to_vec(&json!({"inputs":inputs,"probes":probe,"wasm":STANDARD.encode(bytes)}))?;
    let mut vm = command(&node)?;
    vm.args(["--permission", "--max-old-space-size=96", "-e", DRIVER]);
    let result = runner::run(vm, request, stop, Duration::from_secs(6))?;
    if !result.status.success() {
        let err = String::from_utf8_lossy(&result.stderr);
        evidence["error"] = json!(
            err.lines()
                .find(|s| s.contains("Error:"))
                .unwrap_or("Wasm execution failed")
                .chars()
                .take(220)
                .collect::<String>()
        );
        return Ok(evidence);
    }
    evidence["run"] = serde_json::from_slice(&result.stdout)?;
    Ok(evidence)
}

// Only visible tests, aggregate private counts, and the requested probes leave the VM.
pub fn summarize(data: &V, probe: &[V], result: &V) -> Result<V> {
    let hash = digest(field(data, "source")?);
    ensure!(
        result["source_hash"] == hash && result["build_ms"].is_u64(),
        "Wrong candidate receipt"
    );
    if let Some(error) = result["error"].as_str() {
        return Ok(json!({"pass":false,"error":error,"hash":hash}));
    }
    let run = &result["run"];
    let values = array(&run["values"])?;
    let public = array(&data["cases"])?;
    let private = array(&data["private"])?;
    ensure!(
        values.len() == public.len() + private.len() && field(result, "wasm_hash")?.len() == 64,
        "Missing test evidence"
    );
    let mut failures = Vec::new();
    let mut hidden = 0;
    for (i, (row, value)) in public.iter().chain(private).zip(values).enumerate() {
        let actual = value.as_str().context("Missing answer")?.parse::<i64>()?;
        if row[1] != actual {
            if i >= public.len() {
                hidden += 1;
            } else {
                failures.push(json!({"index":i,"got":actual}));
            }
        }
    }
    let measured = array(&run["probes"])?;
    ensure!(
        measured.len() == probe.len(),
        "Missing experimental results"
    );
    let mut metrics = vec![];
    for (row, input) in measured.iter().zip(probe) {
        let answer = row[0].as_str().context("No measurement")?.parse::<i64>()?;
        let ns = row[1].as_u64().context("No duration")?;
        metrics.push(json!({"len":array(input)?.len(),"result":answer,"ns_for_64":ns}));
    }
    let pass = failures.is_empty() && hidden == 0;
    Ok(
        json!({"pass":pass,"hash":hash,"tested":public.len(),"failed":failures.len(),"examples":failures.iter().take(4).collect::<Vec<_>>(),"private":private.len(),"private_failed":hidden,"measurements":metrics}),
    )
}

pub fn output(data: &V, run: &str) -> Result<PathBuf> {
    ensure!(
        run.len() == 64 && run.bytes().all(|x| x.is_ascii_hexdigit()),
        "Invalid lab run"
    );
    Ok(folder(field(data, "project")?)?.join(format!("candidate-{}", &run[..16])))
}
pub fn export(initial: &V, run: &str, files: &[(&str, Vec<u8>)]) -> Result<()> {
    let data = load(field(initial, "project")?)?;
    for key in ["source", "cases", "private"] {
        ensure!(
            data[key] == initial[key],
            "Lab project changed. Original files preserved. Restart with the current project."
        );
    }
    let dest = output(initial, run)?;
    let parent = dest.parent().context("No project")?;
    let stage = tempfile::Builder::new()
        .prefix("staging-")
        .tempdir_in(parent)?;
    for (name, bytes) in files {
        let path = stage.path().join(name);
        let mut file = fs::File::create_new(&path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    ensure!(!dest.try_exists()?, "Candidate already exists");
    fs::rename(stage.path(), &dest)?;
    verify_output(initial, run, files)
}
pub fn verify_output(initial: &V, run: &str, files: &[(&str, Vec<u8>)]) -> Result<()> {
    let dest = output(initial, run)?;
    for (name, bytes) in files {
        ensure!(
            read(&dest.join(name), bytes.len() as u64)? == *bytes,
            "Candidate changed after testing"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_escape_and_macro_reads() {
        for s in [
            "../x", r"C:\x", "con", "aux", "lpt1", "ab.c", "a/b", "a:b", "",
        ] {
            assert!(folder(s).is_err());
        }
        for s in [
            "mod file;",
            "include_str!(\"x\")",
            "unsafe {}",
            "#![allow()]",
            "extern crate x;",
            "include_bytes /* ! */ ! (\"x\")",
            "macro_rules! a {}",
        ] {
            assert!(check_source(s).is_err());
        }
        assert!(check_source("pub fn solve(x:&[i32])->i64 { (x.len()!=0) as i64 }").is_ok());
        assert!(probes(&json!([[], [1, 2, 3, 4, 5], 1024])).is_err());
        assert!(cases_ok(&json!([[[1.5], 0]]), 3).is_err());
    }
    #[test]
    fn oracle_overrides_forged_pass() -> Result<()> {
        let d = json!({"source":"s","cases":[[[0],0]],"private":[[[9],9]]});
        let mut r = json!({"source_hash":digest("s"),"build_ms":1,"wasm_hash":digest("b"),"pass":true,"run":{"values":["0","0"],"probes":[]}});
        let s = summarize(&d, &[], &r)?;
        assert_eq!(s["pass"], false);
        assert_eq!(s["private_failed"], 1);
        assert_eq!(s["examples"], json!([]));
        r["run"]["values"] = json!(["0"]);
        assert!(summarize(&d, &[], &r).is_err());
        r["run"]["values"] = json!(["0", "9"]);
        assert_eq!(summarize(&d, &[], &r)?["pass"], true);
        r["source_hash"] = json!(digest("changed"));
        assert!(summarize(&d, &[], &r).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "installed toolchain on the dedicated development VM"]
    fn guest_compiler_and_oracle() -> Result<()> {
        let stop = AtomicBool::new(false);
        let mut d = json!({"source":"pub fn solve(x:&[i32])->i64 {x.len() as i64}","cases":[[[1],1]],"private":[[[1,2,3],6]]});
        let p = probes(&json!([[], [1, 2], 20]))?;
        let bad = summarize(&d, &p, &execute(&d, &p, &stop)?)?;
        ensure!(
            bad["private_failed"] == 1,
            "Expected private failure: {bad}"
        );
        d["source"] = json!("pub fn solve(x:&[i32])->i64 {x.iter().map(|v|i64::from(*v)).sum()}");
        let good = summarize(&d, &p, &execute(&d, &p, &stop)?)?;
        ensure!(
            good["pass"] == true && good["measurements"][1]["result"] == 60,
            "{good}"
        );
        d["source"] = json!("pub fn solve(x:&[i32])->i64 {missing}");
        let fail = summarize(&d, &p, &execute(&d, &p, &stop)?)?;
        ensure!(fail["error"].is_string() && fail["pass"] == false);
        println!("Planted fault: {bad}\nCorrected: {good}\nCompile error rejected");
        Ok(())
    }
}
