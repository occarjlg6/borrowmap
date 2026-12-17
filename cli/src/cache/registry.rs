//! First private build of a locked workspace containing generators.
//! The baseline must run in scratch. Look up registry sources offline
//! and require matching Cargo artifacts. No direct links into the target.
use super::*;
use std::io::Read;

const BUILD: &str = "build-script-build-script-build";
const RUN: &str = "run-build-script-build-script-build";

fn read(path: &Path, max: u64) -> Option<String> {
    if !plain(path) || path.metadata().ok()?.len() > max {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn fingerprint(dir: &Path, unit: &str) -> Option<(u64, Value)> {
    let path = dir.join("fingerprint");
    let bytes = read(&path.join(unit), 16)?;
    if bytes.len() != 16 {
        return None;
    }
    // Cargo stores the fingerprint in the text file as an encoded
    // little-endian value. The JSON refers to dependencies numerically.
    let stamp = u64::from_str_radix(&bytes, 16).ok()?.swap_bytes();
    let data = read(&path.join(format!("{unit}.json")), 256 * 1024)?;
    Some((stamp, serde_json::from_str(&data).ok()?))
}

fn compiled(dir: &Path, target: &Value) -> Option<u64> {
    let hash = dir.file_name()?.to_str()?;
    let name = target["name"].as_str()?;
    let source = target["src_path"].as_str()?;
    let script = target["kind"][0] == "custom-build";
    if name.is_empty()
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return None;
    }
    let out = dir.join("out");
    let (unit, dep_info) = if script {
        (BUILD.to_owned(), out.join("build_script_build.d"))
    } else {
        (format!("lib-{name}"), out.join(format!("{name}-{hash}.d")))
    };
    let (stamp, _) = fingerprint(dir, &unit)?;
    let mut line = Vec::new();
    if !plain(&dep_info)
        || File::open(&dep_info)
            .and_then(|f| f.take(16384).read_to_end(&mut line))
            .is_err()
        || !String::from_utf8_lossy(&line)
            .lines()
            .next()
            .is_some_and(|s| {
                let path = source.replace(' ', "\\ ");
                s.split_once(": ")
                    .and_then(|(_, sources)| sources.strip_prefix(&path))
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
            })
    {
        return None;
    }
    let base = format!("lib{name}-{hash}");
    let files = if script {
        vec![format!(
            "build_script_build{}",
            std::env::consts::EXE_SUFFIX
        )]
    } else {
        vec![
            format!("{base}.rmeta"),
            format!("{base}.rlib"),
            format!("{base}.so"),
            format!("{base}.dylib"),
            format!("{name}-{hash}.dll"),
        ]
    };
    files
        .iter()
        .any(|f| {
            out.join(f)
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && workspace::direct(&m))
        })
        .then_some(stamp)
}

// Only accept results produced by a positively identified registry build
// script. A completed Cargo run records both the input script fingerprint
// and its original OUT_DIR. Cargo handles relocation and rechecks freshness.
fn produced_by(dir: &Path, scripts: &BTreeSet<u64>) -> Option<bool> {
    let run = dir.join("run");
    if !same_directory(&run)
        || !plain(&run.join("stdout"))
        || Path::new(read(&run.join("root-output"), 16384)?.trim_end()) != dir.join("out")
    {
        return None;
    }
    let (_, unit) = fingerprint(dir, RUN)?;
    let [dependency] = list(&unit["deps"]) else {
        return None;
    };
    Some(dependency[1] == "build_script_build" && scripts.contains(&dependency[3].as_u64()?))
}

fn recognized(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        && same_directory(&dir.join("fingerprint"))
        && same_directory(&dir.join("out"))
        && fs::read_dir(dir).is_ok_and(|mut entries| {
            entries.all(|e| {
                e.is_ok_and(|e| {
                    matches!(e.file_name().to_str(), Some("out" | "fingerprint" | "run"))
                })
            })
        })
}

fn known(meta: &Value, debug: &Path) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    for p in list(&meta["packages"]) {
        let (Some(n), Some(src)) = (p["name"].as_str(), p["source"].as_str()) else {
            continue;
        };
        if !src.starts_with("registry+")
            || n.is_empty()
            || !n
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            continue;
        }
        let package = debug.join("build").join(n);
        if !same_directory(&package) {
            continue;
        }
        let dirs = subdirs(&package)
            .filter(|dir| recognized(dir))
            .collect::<Vec<_>>();
        let mut scripts = BTreeSet::new();
        for t in list(&p["targets"]).iter().filter(|t| {
            matches!(
                t["kind"][0].as_str(),
                Some("lib" | "rlib" | "proc-macro" | "custom-build")
            )
        }) {
            for dir in &dirs {
                if let Some(stamp) = compiled(dir, t) {
                    if t["kind"][0] == "custom-build" {
                        scripts.insert(stamp);
                    }
                    found.insert(
                        dir.strip_prefix(debug.parent().unwrap())
                            .unwrap()
                            .to_owned(),
                    );
                }
            }
        }
        if !scripts.is_empty() {
            for dir in dirs {
                if produced_by(&dir, &scripts) == Some(true) {
                    found.insert(
                        dir.strip_prefix(debug.parent().unwrap())
                            .unwrap()
                            .to_owned(),
                    );
                }
            }
        }
    }
    found
}

pub(super) fn cold_start(
    run: &crate::runner::Run,
    root: &Path,
    scratch: &Path,
    target: &Path,
) -> Option<usize> {
    let debug = target.join("debug");
    if target != root.join("target")
        || scratch
            .join("target/debug/build")
            .symlink_metadata()
            .is_ok()
        || !same_directory(&debug.join("build"))
    {
        return None;
    }
    let mut command = crate::cargo(scratch);
    command
        .args(["metadata", "--format-version=1", "--offline", "--locked"])
        .env("CARGO_TARGET_DIR", scratch.join("target"))
        .env("CARGO_BUILD_BUILD_DIR", scratch.join("target"));
    let output =
        crate::runner::run(run, command, "Check dependency identities", true, None).ok()?;
    if !output.status.success() {
        return None;
    }
    let meta: Value = serde_json::from_slice(&output.stdout).ok()?;
    let _build = exclusive(&debug.join(".cargo-build-lock"))?;
    let _cargo = exclusive(&debug.join(".cargo-lock"))?;
    let found = known(&meta, &debug);
    let mut seeded = Seeds::copy(found, target, scratch);
    // Unlike the fast workspace baseline, this private workspace must
    // also rebuild its own baseline next time. Keep its private copies.
    let n = seeded.len();
    seeded.0.clear();
    Some(n)
}
