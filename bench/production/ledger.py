"""Replay both async retry failures on a copy of the bundled SQLite fixture.

Fetch the lockfile once if needed, then run entirely offline. No external
database, secrets, Unix-only features, retries over HTTP, or sleeps.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

FIXTURE = Path(__file__).with_name("ledger-sync")
RECEIPT = '{"id":7,"attempts":2,"committed":true}'
SEND_ONCE = """async fn send_once(sender: mpsc::Sender<RemoteRequest>, transfer: Transfer) -> bool {
    let (reply, result) = oneshot::channel();
    let request = RemoteRequest { transfer, reply };
    sender.send(request).await.is_ok() && result.await == Ok(true)
}

"""


def variants(clean):
    inline = clean.replace("        let attempt_transfer = transfer.clone();\n", "")
    start = inline.index("            let request = RemoteRequest {")
    end = inline.index("            sender.send(", start)
    inline = inline[:start] + "            let request = RemoteRequest { transfer, reply };\n" + inline[end:]
    yield "spawn", inline
    start = inline.index("        let sent = tokio::spawn")
    end = inline.index("        if sent {", start)
    helper = (inline[:start] + "        let sent = send_once(sender, transfer).await;\n" + inline[end:])
    yield "helper", helper.replace("pub async fn settle(", SEND_ONCE + "pub async fn settle(")


def run(root, binary):
    def invoke(tool, *args, status=0):
        start = time.monotonic()
        result = subprocess.run([tool, *args], cwd=root, text=True, encoding="utf-8",
                                capture_output=True, timeout=360)
        print(f"{Path(tool).name} {' '.join(args)} · {time.monotonic() - start:.2f} s", flush=True)
        assert result.returncode == status, (result.stderr[-2400:], result.stdout[-2400:])
        return result.stdout

    def contract():
        for features in ([], ["--all-features"]):
            invoke("cargo", "test", "--workspace", "--locked", "--offline", *features)
        out = invoke("cargo", "run", "--quiet", "--offline", "--locked", "-p", "ledger_sync")
        assert out.strip() == RECEIPT, out

    source = root / "src/lib.rs"
    clean = source.read_text(encoding="utf-8")
    contract()
    invoke(binary, "--profile", "ci")
    for name, failing in variants(clean):
        source.write_text(failing, encoding="utf-8", newline="\n")
        original = source.read_bytes()
        out = invoke(binary, "--profile", "ci", "--verify-tests", status=1)
        assert source.read_bytes() == original, name
        report = json.loads((root / "target/borrowmap/latest.json").read_bytes())
        assert len(report["cases"]) == 1 and report["cases"][0]["code"] == "E0382", out
        assert report["tests"]["skipped"] == ["ledger_sync", "reporter"], report["tests"]
        first = next((f for f in report["cases"][0]["fixes"] if f.get("number") == 1), None)
        assert first and "transfer.clone()" in first["patch"], out
        test = first["tests"]
        assert test["ran"] == ["ledger_sync", "reporter"] and not test["incomplete"], test
        assert [test["by_kind"][kind]["passed"] for kind in ("unit", "integration", "doc")] == [1, 3, 1]
        assert test["new_failures"] == 0 and not test["errors"]
        args = ["--report", report["report_id"]]
        invoke(binary, "apply", "1", *args)
        invoke("cargo", "fmt", "--all", "--check")
        contract()
        invoke(binary, "undo", *args)
        assert original == source.read_bytes(), name
        print(f"{name} · both configurations, receipt and recovery passed")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="borrowmap-ledger-") as work:
        os.environ.update(CARGO_NET_OFFLINE="true", CARGO_TERM_COLOR="never", NO_COLOR="1",
                          XDG_STATE_HOME=str(Path(work) / "state"))
        for key in ("CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR",
                    "GIT_WORK_TREE", "GIT_DIR", "GIT_INDEX_FILE"):
            os.environ.pop(key, None)
        copy = Path(work) / "ledger-sync"
        shutil.copytree(FIXTURE, copy, ignore=shutil.ignore_patterns("target"))
        run(copy, args.binary.resolve(strict=True))
