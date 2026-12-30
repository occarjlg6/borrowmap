"""Check, repair and undo a project that is pinned to an older Rust.

Run with python3 cli/tests/old_rust.py cli/target/release/cargo-borrowmap 1.75.0
Install that toolchain first. Before 1.83, rustc reports its closing count
of errors as one more error, without a place in the source.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

BIN = Path(sys.argv[1]).resolve()
SOURCE = '''fn log_name(name: String) {
    println!("logging: {name}");
}

fn main() {
    let user = String::from("Ada");
    log_name(user);
    println!("done: {user}");
}
'''


def main(root, toolchain):
    env = dict(os.environ, CARGO_NET_OFFLINE="true", XDG_STATE_HOME=str(root / "state"))
    env.pop("RUSTUP_TOOLCHAIN", None)
    project = root / "greeting"
    (project / "src").mkdir(parents=True)
    (project / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname = "greeting"\nversion = "0.1.0"\nedition = "2021"\n')
    (project / "rust-toolchain.toml").write_text(f'[toolchain]\nchannel = "{toolchain}"\n')
    source = project / "src/main.rs"
    source.write_text(SOURCE)

    def run(*args, status=0):
        proc = subprocess.run(args, cwd=project, env=env, capture_output=True, text=True, timeout=120)
        assert proc.returncode == status, (args, proc.returncode, proc.stderr)
        return proc.stdout

    report = json.loads(run(BIN, "borrowmap", "--json", status=1))
    assert report["by"]["version"] == toolchain, report["by"]
    assert [c["code"] for c in report["cases"]] == ["E0382"] and not report["other"]
    assert report["cases"][0]["fixes"][0]["check"] == "ok"
    run(BIN, "borrowmap", "apply", "1", "--report", report["report_id"])
    assert run("cargo", "run", "--quiet") == "logging: Ada\ndone: Ada\n"
    run(BIN, "borrowmap", "undo")
    assert source.read_text() == SOURCE
    print(f"Repaired and restored a project on Rust {toolchain}")


with tempfile.TemporaryDirectory(prefix="bm old rust ") as folder:
    main(Path(folder).resolve(), sys.argv[2])
