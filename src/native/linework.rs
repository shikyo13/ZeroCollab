//! Bounded Linework operations in an assigned worktree. Writes only create staging files.
//! The CLI is the compatibility path for other patterns and large result sets.
use linework_search::{
    matcher::{Case, Spec, Syntax},
    pick::{Choice, Pick, Types},
    sweep::{self, Query},
    walk,
};
use std::{
    ffi::{c_char, CStr},
    fs::File,
    io::{ErrorKind, Write},
    os::windows::fs::FileExt,
    panic::{catch_unwind, AssertUnwindSafe},
    path::Path,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
};

const CAP: usize = 524_288;
const MAX_FILE: u64 = 262_144;

fn collect(root: &str, text: &str, omit: &str, flags: u32, dest: &mut [u8]) -> Option<usize> {
    if !Path::new(root).is_absolute()
        || flags > 4
        || (flags != 4 && text.is_empty())
        || text.len() > 16_384
        || !omit.starts_with("!**/")
    {
        return None;
    }
    let choices =
        [omit.to_owned(), format!("{omit}/**")].map(|glob| Choice::Glob { glob, fold: true });
    let pick = Pick::new(&choices, &Types::default(), true).ok()??;
    let retry = AtomicBool::new(false);
    let used = AtomicUsize::new(0);
    let failure = |_: &str, _: &str| retry.store(true, Relaxed);
    let mut opts = walk::Options {
        hidden: true,
        ignore: false,
        follow: false,
        max_filesize: (flags != 4).then_some(MAX_FILE),
        pick: Some(&pick),
        failure: Some(&failure),
        ..Default::default()
    };
    opts.threads = opts.threads.min(6);
    if flags == 4 {
        let groups = walk::walk(
            Path::new(root),
            opts,
            Vec::new,
            |files: &mut Vec<String>, found| {
                let size = found.path.len() + 1;
                if retry.load(Relaxed) || used.fetch_add(size, Relaxed) + size > dest.len() {
                    retry.store(true, Relaxed);
                } else {
                    files.push(found.path.to_owned());
                }
            },
        )
        .ok()?;
        if retry.load(Relaxed) {
            return None;
        }
        let files: Vec<_> = groups.into_iter().flatten().collect();
        let mut names: Vec<_> = files.iter().map(|s| (s.to_lowercase(), s)).collect();
        names.sort_unstable();
        let mut end = 0;
        for (_, name) in names {
            let next = end + name.len();
            dest.get_mut(end..next)?.copy_from_slice(name.as_bytes());
            *dest.get_mut(next)? = 0;
            end = next + 1;
        }
        return Some(end);
    }
    let query = Query::build(&Spec {
        patterns: vec![text.to_owned()],
        syntax: if flags & 2 == 0 {
            Syntax::Fixed
        } else {
            Syntax::Regex
        },
        case: if flags & 1 != 0 {
            Case::Insensitive
        } else {
            Case::Sensitive
        },
        crlf: true,
        ..Spec::default()
    })
    .ok()?;
    // Each worker only appends to its own buffer. Reserve a global byte budget
    // before each append. On overflow discard the entire partial result. Taking
    // the first racing workers' rows would make the page order unpredictable.
    let found = sweep::tree_with(Path::new(root), opts, &query, &|path, bytes, hits, out| {
        let mut count = 0;
        for hit in hits {
            let raw = &bytes[hit.start..hit.end];
            let line = raw.strip_suffix(b"\r").unwrap_or(raw);
            let size = path.len() + line.len() + 23;
            if line.len() > 1000
                || retry.load(Relaxed)
                || used.fetch_add(size, Relaxed) + size > dest.len()
            {
                retry.store(true, Relaxed);
                break;
            }
            if write!(out, "{path}\0{}\0", hit.number).is_err() {
                retry.store(true, Relaxed);
                break;
            }
            out.extend_from_slice(line);
            out.push(0);
            count += 1;
        }
        count
    })
    .ok()?;
    if retry.load(Relaxed) {
        return None;
    }
    let mut size = 0;
    for (_, bytes) in sweep::in_order(&found) {
        dest.get_mut(size..size + bytes.len())?
            .copy_from_slice(bytes);
        size += bytes.len();
    }
    Some(size)
}

/// Returns bytes written as repeated path, decimal line, text (each NUL-ended).
/// Flag 4 returns NUL-ended relative paths only.
/// A negative return means the caller must discard output and use the CLI.
///
/// # Safety
/// Caller owns three readable, NUL-terminated UTF-8 strings and a separate,
/// initialized, writable buffer of exactly capacity bytes for the entire call.
/// No pointer is retained. No worker may outlive the synchronous search.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zc_lw_find_v1(
    root: *const c_char,
    text: *const c_char,
    omit: *const c_char,
    flags: u32,
    output: *mut u8,
    capacity: usize,
) -> isize {
    if root.is_null() || text.is_null() || omit.is_null() || output.is_null() || capacity != CAP {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the caller pins all three C strings and the disjoint zeroed
        // byte buffer until this call returns. Length is checked above.
        let (root, text, omit, dest) = unsafe {
            (
                CStr::from_ptr(root),
                CStr::from_ptr(text),
                CStr::from_ptr(omit),
                std::slice::from_raw_parts_mut(output, capacity),
            )
        };
        collect(
            root.to_str().ok()?,
            text.to_str().ok()?,
            omit.to_str().ok()?,
            flags,
            dest,
        )
    }))
    .ok()
    .flatten()
    .map_or(-1, |n| n as isize)
}

/// Single-piece lw split for bounded input. Mirrors chunks::read_at and
/// split::copy_to, with the caller's buffer replacing the stdout pipe.
/// One bounded write does not need the CLI's extra 8 MiB streaming buffer.
///
/// # Safety
/// A live NUL-terminated UTF-8 path. For op 0, buffer points to len writable
/// initialized bytes. For op 1 it points to len readable bytes. The caller
/// pins both arguments and holds exclusive access to writable memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zc_lw_piece_v1(
    path: *const c_char,
    op: u32,
    buffer: *mut u8,
    len: usize,
) -> isize {
    if path.is_null() || buffer.is_null() || len > MAX_FILE as usize || op > 1 {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the caller owns the path and the buffers until return.
        let name = unsafe { CStr::from_ptr(path) }.to_str().ok()?;
        let target = Path::new(name);
        if !target.is_absolute() {
            return None;
        }
        if op == 1 {
            // Publication and destination revision validation belong to the room.
            // This call can only create a previously absent staging file.
            if target.file_name()?.to_str()? != "out-aa" {
                return None;
            }
            let mut file = File::create_new(target).ok()?;
            // SAFETY: the input stays pinned and is never written.
            let data = unsafe { std::slice::from_raw_parts(buffer, len) };
            file.write_all(data).ok()?;
            return Some(len);
        }
        let file = File::open(target).ok()?;
        if file.metadata().ok()?.len() != len as u64 {
            return None;
        }
        // SAFETY: the destination belongs exclusively to this call.
        let data = unsafe { std::slice::from_raw_parts_mut(buffer, len) };
        let mut at = 0;
        while at < len {
            match file.seek_read(&mut data[at..], at as u64) {
                Ok(0) => return None,
                Ok(n) => at += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
        }
        Some(at)
    }))
    .ok()
    .flatten()
    .map_or(-1, |n| n as isize)
}
