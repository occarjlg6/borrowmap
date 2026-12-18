"""Drive the shipped binary on a real POSIX terminal, with no test-only CLI.

Run with python3 cli/tests/tui.py cli/target/release/cargo-borrowmap
The rendering tests in Rust cover spatial layout. This suite checks effects,
raw mode, process cancellation and terminal detection using only the stdlib.
"""
import faulthandler
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

BIN = Path(sys.argv[1]).resolve()
ALT = b"\033[?1049h"
LEAVE = b"\033[?1049l"
ANSI = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]")
ENV = dict(os.environ, TERM="xterm-256color", CARGO_TERM_COLOR="never")
for key in ("CI", "BORROWMAP_UI", "BORROWMAP_MOUSE", "NO_COLOR"):
    ENV.pop(key, None)


class Session:
    def __init__(self, root, *args, size=(86, 26), argv=None, **extra):
        self.master, self.slave = pty.openpty()
        # Readiness on Darwin can change during a resize or mode change.
        # A stale notification must not defeat the deadline in wait().
        os.set_blocking(self.master, False)
        self.original = self.settings()
        self.data = bytearray()
        self.at = 0
        self.resize(*size)
        self.proc = subprocess.Popen(
            argv or [BIN, "borrowmap", *args], cwd=root,
            stdin=self.slave, stdout=self.slave, stderr=self.slave,
            # On macOS a session leader can acquire the slave as its
            # controlling terminal and revoke it on exit. Keep the slave
            # available for the parent's post-exit termios comparison.
            env={**ENV, **extra}, start_new_session=sys.platform != "darwin",
        )

    def settings(self):
        # XNU sets the transient PENDIN bit when ICANON is restored.
        # Ask the driver about pending input (ttnread) before sampling it.
        # This neither consumes the input nor sets or masks any flags.
        if sys.platform == "darwin":
            fcntl.ioctl(self.slave, termios.FIONREAD, bytes(4))
        return termios.tcgetattr(self.slave)

    def resize(self, width, height):
        size = struct.pack("HHHH", height, width, 0, 0)
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, size)
        if hasattr(self, "proc"):
            self.proc.send_signal(signal.SIGWINCH)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(10)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait(10)
        if self.master is not None:
            os.close(self.master)
        os.close(self.slave)

    def drain(self, timeout):
        if select.select([self.master], [], [], timeout)[0]:
            try:
                chunk = os.read(self.master, 65536)
            except BlockingIOError:
                return False
            if not chunk:
                return False
            self.data.extend(chunk)
            return True
        return False

    def settle(self, quiet=0):
        deadline = time.monotonic() + 5
        while self.drain(quiet):
            if time.monotonic() > deadline:
                raise AssertionError(("terminal kept redrawing", self.data[-240:]))

    def wait(self, text, timeout=60):
        end = time.monotonic() + timeout
        word = text if isinstance(text, bytes) else text.encode()
        while True:
            data = bytes(self.data[self.at:])
            if word in data or word.replace(b" ", b"") in ANSI.sub(b"", data).replace(b" ", b""):
                return
            if time.monotonic() > end or (not self.drain(0.05) and self.proc.poll() is not None):
                raise AssertionError((word, self.proc.poll(), ANSI.sub(b"", data)[-1000:]))

    def send(self, keys):
        self.settle()
        self.at = len(self.data)
        data = keys.encode()
        assert select.select([], [self.master], [], 3)[1], "terminal input stalled"
        written = os.write(self.master, data)
        assert written == len(data), "terminal accepted partial input"

    def back(self):
        # Let the terminal consume Esc before sending another character.
        # Otherwise the pair can be decoded as an Alt chord. The footer
        # may stay untouched, so synchronise on the end of the redraw.
        self.send("\033")
        assert self.drain(3)
        self.settle(.12)

    def done(self, code, screen=True):
        end = time.monotonic() + 20
        while self.proc.poll() is None and time.monotonic() < end:
            self.drain(0.05)
        self.settle()
        assert self.proc.poll() == code, (self.proc.poll(), code, self.data[-300:])
        restored = self.settings()
        assert restored == self.original, ("terminal settings leaked", self.original, restored)
        assert (ALT in self.data) == screen and (LEAVE in self.data) == screen
        if screen:
            assert self.data.index(ALT) < self.data.index(LEAVE)
            assert b"\033[?25h" in self.data, "cursor was left hidden"
            if b"\033[?1006h" in self.data:
                assert self.data.index(b"\033[?1006l") < self.data.index(LEAVE)


def main(base):
    root = base / "demo dir"
    ENV["XDG_STATE_HOME"] = str(base / "state")
    (root / "src").mkdir(parents=True)
    (root / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname="salute"\nversion="0.1.0"\nedition="2021"\n'
    )
    main = root / "src/main.rs"
    before = b'''fn log_name(name: String) {
    println!("logging: {name}");
}

fn main() {
    let user = String::from("Ada");
    log_name(user);
    println!("done: {user}");
}
'''
    main.write_bytes(before)
    data = root / "target/borrowmap"
    report = data / "latest.json"
    with Session(root, "--offline", size=(80, 24)) as ui:
        ui.wait(ALT)
        ui.wait("View change")
        ui.wait("E0382")
        assert report.exists() and not (data / "index.html").exists()
        ui.send("\r")
        ui.wait("log_name(&user)")
        assert main.read_bytes() == before
        ui.back()
        ui.wait("View change", 5)
        ui.send("\t")
        ui.wait("Inspector", 5)
        ui.send("2jj")
        ui.wait("Read first")
        ui.wait('Runs println!')
        ui.send("a")
        ui.wait("Type 3 then Enter")
        ui.send("y2\r")
        ui.wait("numbers must match")
        assert main.read_bytes() == before
        ui.send("\033")
        ui.wait("Read first")
        ui.send("kkd")
        ui.wait("Enter chooses this fix")
        ui.send("a")
        ui.send("\033")
        ui.wait("Can apply")
        ui.send("a")
        ui.wait("y confirm")
        ui.resize(35, 8)
        ui.wait("Enlarge")
        # A SIGWINCH can overtake input still queued on the PTY. Finish
        # the small-screen turn before sending the second resize.
        ui.send("y")
        ui.settle(.12)
        assert main.read_bytes() == before
        ui.resize(125, 36)
        ui.wait("y confirm")
        assert main.read_bytes() == before
        ui.send("y")
        ui.wait("Applied")
        assert b"log_name(&user)" in main.read_bytes()
        ui.send("u")
        ui.wait("Undo last apply")
        ui.send("y")
        ui.wait("Undone")
        assert main.read_bytes() == before
        ui.send("q")
        ui.done(1)
        assert b"Undone" in bytes(ui.data).split(LEAVE)[-1]
    print("PASS interactive check, compare, typed risk, resize, apply, undo and terminal restoration")

    with Session(root, "--offline", "--tui", NO_COLOR="1", BORROWMAP_UI="plain") as ui:
        ui.wait("View change")
        ui.send("\ra")
        ui.wait("y confirm")
        new = before + b"\n// saved by the editor\n"
        main.write_bytes(new)
        ui.send("y")
        ui.wait("changed")
        assert main.read_bytes() == new
        # The footer stays on screen behind a dialog, so closing one need
        # not print it again.
        ui.back()
        ui.send("q")
        ui.done(1)
        assert not re.search(rb"\033\[(?:38|48);", ui.data)
    print("PASS edits between preview and confirmation are protected")

    marker = base / "cargo-ran"
    tool = base / "bin"
    tool.mkdir()
    fake = tool / "cargo"
    fake.write_text('#!/bin/sh\ntouch "$MARKER"\nexit 77\n')
    fake.chmod(0o755)
    env = dict(PATH=str(tool) + os.pathsep + ENV["PATH"], MARKER=str(marker))
    # Outside the source checkout. Fake a headless browser and make any
    # Cargo invocation (even metadata) observable. No project data may
    # reach the browser or be written back while consulting the guide.
    opened = base / "browser-argument"
    launcher = tool / ("open" if sys.platform == "darwin" else "xdg-open")
    launcher.write_text('#!/bin/sh\n[ "$#" = 1 ] || exit 9\nprintf %s "$1" > "$OPENED"\nexit 3\n')
    launcher.chmod(0o755)
    trusted = report.read_bytes()
    token = json.loads(trusted)["report_id"]
    for host in ("vscode", "xterm"):
        with Session(root, "show", size=(80, 24), **env, TERM_PROGRAM=host,
                     OPENED=str(opened)) as ui:
            ui.wait("Read only")
            ui.send("H")
            ui.wait("Guide", 4)
            ui.send("/")
            ui.wait("Search all", 4)
            ui.send("H")
            ui.wait("matches", 4)
            ui.send("\x15--low-storage\r")
            ui.wait("Match ", 4)
            ui.send("b")
            ui.wait("Browser unavailable", 4)
            page = Path(opened.read_text())
            assert page.parent.samefile(base / "state/borrowmap")
            html = page.read_text()
            assert "cargo borrowmap show r1" in html and "default-src 'none'" in html
            assert not any(s in html for s in ("<script", str(root), token, "salute"))
            ui.back()
            ui.send("K")
            ui.wait("Workspace storage", 4)
            ui.send("H")
            ui.wait("Manage disk use", 4)
            ui.back()
            ui.send("c")
            ui.wait("Clean this cache", 4)
            ui.back()
            assert (data / "scratch").is_dir()
            ui.send("q")
            ui.done(0)
    with Session(root, "show", size=(86, 26), **env) as ui:
        ui.wait("Read only")
        ui.send("K")
        ui.wait("Workspace storage", 4)
        ui.send("c")
        ui.wait("Clean this cache", 4)
        extra = data / "scratch/fresh"
        extra.write_text("changed after preview")
        ui.send("y")
        ui.wait("Cache changed", 4)
        assert extra.exists()
        ui.back()
        ui.send("K")
        ui.wait("Workspace storage", 4)
        ui.send("c")
        ui.wait("Clean this cache", 4)
        ui.send("y")
        ui.wait("Freed", 4)
        assert not (data / "scratch").exists()
        ui.send("q")
        ui.done(0)
    assert not marker.exists() and report.read_bytes() == trusted and main.read_bytes() == new
    print("PASS offline guide, failed opener, safe cache preview, drift refusal and cleanup without Cargo")

    with Session(root, "show", size=(60, 20), **env) as ui:
        ui.wait("Read only")
        ui.send("r")
        ui.wait("y start")
        ui.back()
        ui.send("q")
        ui.done(0)
    for options, extra in [
        (["show", "--plain"], {}), (["show"], {"CI":"true"}),
        (["show"], {"TERM":"dumb"}), (["show"], {"BORROWMAP_UI":"plain"}),
        (["report", "--html"], {}), (["--help"], {}), (["--version"], {}),
    ]:
        with Session(root, *options, **env, **extra) as ui:
            ui.done(0, screen=False)
    assert not marker.exists()
    assert (data / "index.html").exists()
    print("PASS stale snapshot, saved HTML without Cargo, plain, CI, TERM and env overrides")

    # Arm from a run that explicitly executed tests. Each automatic refresh
    # must drop that permission. A rapid save burst should yield one report.
    def new_report(ui, previous):
        end = time.monotonic() + 60
        while time.monotonic() < end:
            ui.drain(.03)
            if report.exists():
                try:
                    saved = json.loads(report.read_text())
                except FileNotFoundError:
                    continue
                if saved["report_id"] != previous:
                    return saved
        raise AssertionError(("refresh did not complete", ui.data[-300:]))

    with Session(root, "--offline", "--verify-tests") as ui:
        ui.wait("View change")
        first = json.loads(report.read_text())
        assert first["invocation"]["tests"]
        ui.send("W")
        ui.wait("start watch")
        ui.send("y")
        auto = new_report(ui, first["report_id"])
        assert not auto["invocation"]["tests"] and "tests" not in auto
        # Generated output must never create a refresh loop.
        (root / "target/irrelevant.rs").write_text("ignored")
        for i in range(6):
            main.write_bytes(new + f"// save {i}\n".encode())
            ui.drain(.04)
        refreshed = new_report(ui, auto["report_id"])
        assert not refreshed["invocation"]["tests"] and "tests" not in refreshed
        end = time.monotonic() + 1.4
        while time.monotonic() < end:
            ui.drain(.05)
        assert json.loads(report.read_text())["report_id"] == refreshed["report_id"]
        ui.send("W")
        ui.wait("Watch off")
        ui.send("q")
        ui.done(1)
        assert b"cargo borrowmap show --report " in bytes(ui.data).split(LEAVE)[-1]
    new = main.read_bytes()
    print("PASS repeated saves coalesce, generated output ignored, no tests on save")

    token = json.loads(report.read_text())["report_id"]
    fake.write_text('#!/bin/sh\ntouch "$MARKER"\nsleep 40\n')
    with Session(root, "--offline", **env) as ui:
        ui.wait(ALT)
        end = time.monotonic() + 8
        while not marker.exists():
            assert time.monotonic() < end
            ui.drain(.02)
        ui.send("\x03")
        ui.wait("Cancelled", 10)
        ui.send("q")
        ui.done(130)
    assert json.loads(report.read_text())["report_id"] == token
    assert main.read_bytes() == new
    print("PASS Ctrl+C stops a live child, preserves previous report and restores terminal")

    with Session(root, "--offline", **env) as ui:
        ui.wait("cancel")
        ui.send("\033[<0;80;26M")
        # A normal click can span more than one progress frame.
        time.sleep(.28)
        ui.send("\033[<0;80;26m")
        ui.wait("Cancelled", 10)
        ui.send("q")
        ui.done(130)
    assert json.loads(report.read_text())["report_id"] == token
    assert main.read_bytes() == new
    print("PASS clicking Cancel across progress redraws preserves the prior report")

    with Session(root, "show", **env) as ui:
        ui.wait("View change")
        ui.proc.send_signal(signal.SIGTERM)
        ui.done(130)
    print("PASS termination restores cursor, alternate screen and input settings")

    # Closing a terminal tab may deliver EOF without sending SIGHUP. In
    # particular there is no controlling terminal in this test session.
    with Session(root, "show", **env) as ui:
        ui.wait("View change")
        ui.settle(.05)
        os.close(ui.master)
        ui.master = None
        assert ui.proc.wait(5) == 130
    assert json.loads(report.read_text())["report_id"] == token
    print("PASS closing a terminal exits the reviewer without an orphaned reader")

    # A private comparison has multiple observations per site. Opening a
    # saved one must never evaluate the commands printed in the build list.
    (root / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname="salute"\nversion="0.1.0"\nedition="2021"\n'
        '[features]\nremote=[]\n'
    )
    body = b'pub fn shared(s:String)->String {s.clone()}\n' + (
        b'#[cfg(feature="remote")]\npub fn remote(s:String)->String {s.to_owned()}\n'
        b'#[test]fn unit(){assert_eq!(shared("a".into()),"a");}\nfn main() {}\n'
    )
    main.write_bytes(body)
    run = subprocess.run([BIN, "audit", "--matrix", "--verify-tests", "--offline", "--json"],
                         cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=ENV,
                         check=True, timeout=180)
    assert json.loads(run.stdout)["matrix"]["completed"] == 2
    marker.unlink()
    with Session(root, "show", size=(115, 34), **env) as ui:
        ui.wait("M builds")
        ui.send("M")
        ui.wait("Configurations")
        ui.send("remote\r")
        ui.wait("Recheck this build")
        ui.send("\033")
        ui.wait("Configurations")
        ui.back()
        ui.send("G")
        ui.wait("Audit coverage")
        ui.back()
        ui.send("T")
        ui.wait("Test evidence")
        ui.back()
        ui.send("/config:m2\r")
        ui.wait("config:m2")
        ui.send("a")
        ui.wait("Inspect only")
        assert b"Cannot apply" not in ui.data
        ui.send("e")
        ui.wait("Configurations")
        ui.back()
        ui.send("q")
        ui.done(0)
    assert not marker.exists() and main.read_bytes() == body
    print("PASS configuration explorer, gaps, per-build tests and read-only navigation without Cargo")

    # Pause in the second configuration, after the first one has finished.
    # An editor save must survive cancellation and stale-report navigation.
    previous = report.read_bytes()
    (root / "build.rs").write_text("""
fn main() {
    if std::env::var_os("CARGO_FEATURE_REMOTE").is_some() {
        std::fs::write(std::env::var_os("READY").unwrap(), b"started").unwrap();
        std::thread::sleep(std::time::Duration::from_secs(40));
    }
}
""")
    edited = body + b"// unsaved in the previous report\n"
    with Session(root, "audit", "--matrix", "--offline", READY=str(marker)) as ui:
        ui.wait(ALT)
        deadline = time.monotonic() + 40
        while not marker.exists():
            assert time.monotonic() < deadline, ui.data[-500:]
            ui.drain(.05)
        main.write_bytes(edited)
        ui.send("\x03")
        ui.wait("Cancelled", 10)
        ui.send("q")
        ui.done(130)
    assert main.read_bytes() == edited and report.read_bytes() == previous
    with Session(root, "show", size=(115, 34)) as ui:
        ui.wait("Stale analysis", 10)
        ui.send("a")
        # Ratatui sends only changed cells. It can skip the shared 'a'
        # in the previous and replacement messages.
        ui.wait("only snapshot", 5)
        ui.send("q")
        ui.done(0)
    assert main.read_bytes() == edited and report.read_bytes() == previous
    print("PASS cancelling a second build preserves the previous matrix and an editor save")


def guided_examples(base):
    tutorial = Path(__file__).resolve().parents[1] / "tutorial.py"
    examples = base / "examples"
    subprocess.run([sys.executable, "-B", tutorial, examples], check=True, stdout=subprocess.PIPE)

    root = examples / "stockroom"
    report = root / "target/borrowmap/latest.json"
    sources = {p: p.read_bytes() for p in root.glob("*/src/lib.rs")}
    with Session(root, "--profile", "ci", "--offline", size=(94, 28)) as ui:
        ui.wait("View change")
        previous = report.read_bytes()
        ui.send("t")
        ui.wait("Run the project's tests?", 5)
        assert report.read_bytes() == previous
        ui.send("y")
        ui.wait("1 failed", 120)
        fixes = json.loads(report.read_bytes())["cases"][0]["fixes"]
        assert [f["tests"]["passed"] for f in fixes[:2]] == [2, 2]
        assert fixes[2]["tests"]["new_failures"] == 1 and not fixes[2].get("number")
        ui.send("\033[B\033[B\r")
        ui.wait("first_delivery", 5)
        ui.send("q")
        ui.done(1)
        assert all(p.read_bytes() == before for p, before in sources.items())

    root = examples / "audit"
    lib = root / "src/lib.rs"
    before = lib.read_bytes()
    with Session(root, "--offline", size=(80, 24)) as ui:
        ui.wait("Review working code")
        ui.send("\r")
        ui.wait("Switch to Audit?", 5)
        ui.send("y")
        ui.wait("Manual only")
        ui.send("\033[B\r")
        ui.wait("width(text: &String)", 5)
        ui.send("a")
        ui.wait("Inspect only", 5)
        assert lib.read_bytes() == before
        ui.back()
        ui.wait("View change", 5)
        ui.send("k\r")
        # The footer reuses cells from "Enter". Wait for the diff status,
        # since a terminal redraw only transmits cells that changed.
        ui.wait("Can apply", 5)
        ui.send("a")
        ui.wait("y confirm")
        assert lib.read_bytes() == before
        ui.send("y")
        ui.wait("Applied")
        ui.wait("Check again", 5)
        assert lib.read_bytes() == before.replace(b"name.clone()", b"name")
        ui.send("u")
        ui.wait("Undo last apply")
        ui.send("y")
        # "Undone" and "Applied" share an e at the same cell.
        ui.wait("last apply.", 5)
        ui.send("q")
        ui.done(0)
        assert b"Undone" in bytes(ui.data).split(LEAVE)[-1]
        assert lib.read_bytes() == before
    print("PASS guided comparison, blocked and manual review, confirmed apply and exact undo")


def marked_edits(base):
    root = base / "two modules"
    (root / "src").mkdir(parents=True)
    (root / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname="dispatch"\nversion="0.1.0"\nedition="2021"\n'
    )
    (root / "src/lib.rs").write_text("mod cold; mod warm;\n")
    original = {}
    for module in ("cold", "warm"):
        file = root / f"src/{module}.rs"
        body = f"pub fn {module}() -> i32 {{\n    let temperature = 0;\n    temperature = 1;\n    temperature\n}}\n"
        original[file] = body.encode()
        file.write_bytes(original[file])
    report = root / "target/borrowmap/latest.json"
    with Session(root, "--offline", size=(126, 34)) as ui:
        ui.wait("View change")
        token = json.loads(report.read_text())["report_id"]
        ui.send("\t")
        ui.wait("Findings", 5)
        ui.send("1 j /path:src/warm.rs\ra")
        ui.wait("hidden by the current filter", 10)
        ui.wait("Type 1 2 then Enter", 5)
        ui.send("2\r")
        ui.wait("numbers must match", 5)
        assert all(p.read_bytes() == b for p, b in original.items())
        ui.send("\x7f1 2\r")
        ui.wait("Applied")
        assert all(b"let mut temperature" in p.read_bytes() for p in original)
        ui.send("q")
        ui.done(1)
        assert b"undo --dry-run" in bytes(ui.data).split(LEAVE)[-1]
    with Session(root, "show", "--report", token) as ui:
        ui.wait("Read only")
        ui.send("u")
        ui.wait("Undo last apply")
        ui.send("y")
        ui.wait("Undone")
        assert all(p.read_bytes() == b for p, b in original.items())
        ui.send("q")
        ui.done(0)
    print("PASS marked edits outside the filter require exact IDs, recheck jointly and undo across files")

    with Session(root, "--offline", size=(126, 34)) as ui:
        ui.wait("View change")
        first = json.loads(report.read_text())["report_id"]
        ui.send("a")
        ui.wait("y confirm")
        other = subprocess.run([BIN, "--offline", "--json"], cwd=root, env=ENV,
                               capture_output=True, timeout=60)
        assert other.returncode == 1 and json.loads(other.stdout)["report_id"] != first
        ui.send("y")
        ui.wait("No new selection", 5)
        assert all(p.read_bytes() == b for p, b in original.items())
        ui.back()
        ui.send("a")
        ui.wait("snapshot.", 5)
        ui.send("q")
        ui.done(1)
        assert b"Outdated report" in bytes(ui.data).split(LEAVE)[-1]
    print("PASS another terminal replacing the snapshot cannot redirect a pending apply")


def confirmations(base):
    state = base / "preferences"
    root = base / "remember"
    other = base / "another"
    for folder in (root, other):
        (folder / "src").mkdir(parents=True)
        (folder / "Cargo.toml").write_text(
            '[workspace]\n[package]\nname="sample"\nversion="0.1.0"\nedition="2021"\n'
            '[features]\nextra=[]\n'
        )
        (folder / "src/lib.rs").write_text("pub fn value() -> u8 { 1 }\n")

    def live(folder=root, *args):
        return Session(folder, "--offline", *args, XDG_STATE_HOME=str(state))

    def saved(suffix):
        return list((state / "borrowmap").glob("*.allow-" + suffix))

    with live() as ui:
        ui.wait("Review working code")
        ui.send("W")
        ui.wait("Shift+Y")
        ui.back()
        assert not saved("*")
        ui.send("x")
        ui.wait("Switch to Audit?")
        ui.send("Y")
        ui.wait("No confirmed audit findings", 12)
        assert len(saved("audit")) == 1
        ui.send("x")
        ui.wait("Switch to Check?")
        ui.send("y")
        ui.wait("Review working code", 12)
        assert not saved("check")
        ui.send("t")
        ui.wait("Run the project's tests?")
        ui.send("Y")
        ui.drain(.1)
        assert not saved("tests")
        ui.back()
        ui.send("q")
        ui.done(0)
    with live() as ui:
        ui.wait("Review working code")
        ui.send("x")
        ui.wait("No confirmed audit findings", 12)
        assert b"Switch to Audit?" not in ui.data[ui.at:]
        ui.send("W")
        ui.wait("Watch saved files")
        ui.send("Y")
        ui.wait("watching", 12)
        ui.wait("audited", 12)
        assert saved("watch")
        ui.send("q")
        ui.done(0)
    assert not list(root.rglob("*.allow-*"))
    for folder, args in [(other, []), (root, ["-F", "extra"])]:
        with live(folder, *args) as ui:
            ui.wait("Review working code")
            ui.send("x")
            ui.wait("Switch to Audit?", 10)
            ui.back()
            ui.send("q")
            ui.done(0)
    with (root / "Cargo.toml").open("a") as out:
        out.write("changed=[]\n")
    with live() as ui:
        ui.wait("Review working code")
        ui.send("x")
        ui.wait("Switch to Audit?", 10)
        ui.back()
        ui.send("\x10remembered\r")
        ui.wait("Reset all in this workspace")
        ui.send("\r")
        ui.wait("BorrowMap will ask")
        assert not saved("audit") and saved("watch")
        ui.send("R")
        ui.wait("Reset all in this workspace")
        ui.send("all\r")
        ui.wait("BorrowMap will ask")
        assert not saved("*")
        ui.send("q")
        ui.done(0)
    print("PASS per-action consent, restart, scope drift, protected tests and preference reset")


def click_actions(base):
    root = base / "feature clicks"
    (root / "src").mkdir(parents=True)
    (root / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname="sample"\nversion="0.1.0"\nedition="2021"\n'
        '[features]\nalloc=[]\njson=[]\n'
    )
    lib = root / "src/lib.rs"
    original = "pub fn value() -> u8 { 1 }\n"
    lib.write_text(original)
    path = root / "target/borrowmap/latest.json"
    # SGR left press/release on the second action, one-based coordinates.
    click = "\033[<0;13;11M\033[<0;13;11m"
    with Session(root, "--offline", size=(80, 22)) as ui:
        ui.wait("Check with alloc")
        assert b"\033[?1006h" in ui.data
        ui.send(click)
        ui.wait("Check with json", 20)
        current = json.loads(path.read_text())
        assert current["invocation"]["flags"] == ["--offline", "--features=alloc"]
        assert current["active_features"]["sample"] == ["alloc"]
        assert not current["invocation"]["tests"]
        ui.send("A")
        ui.wait("Default features")
        ui.send("A\r")
        ui.wait("all features", 20)
        ui.wait("Review working code", 20)
        current = json.loads(path.read_text())
        assert "--all-features" in current["invocation"]["flags"]
        assert set(current["active_features"]["sample"]) == {"alloc", "json"}
        ui.send("q")
        ui.done(0)
        assert ui.data.count(ALT) == ui.data.count(LEAVE) == 1
    with Session(root, "--offline", size=(80, 22), BORROWMAP_MOUSE="0") as ui:
        ui.wait("Check with alloc")
        assert b"\033[?1006h" not in ui.data
        ui.send(click)
        ui.send("q")
        ui.done(0)
        assert json.loads(path.read_text())["invocation"]["flags"] == ["--offline"]
    assert lib.read_text() == original
    print("PASS one terminal, feature click, picker, mouse opt-out and restoration")


def check_panic():
    # Test-only injection via the unit test harness. No hidden panic path
    # is compiled into the executable users install.
    command = ["cargo", "test", "--offline", "--locked", "--bin", "cargo-borrowmap",
               "--", "--exact", "tui::tests::panic_in_terminal_restores_screen",
               "--ignored", "--nocapture"]
    with Session(Path(__file__).resolve().parents[1], argv=command) as ui:
        ui.wait("panic recovered", 180)
        ui.done(0)
        assert ui.data.index(LEAVE) < ui.data.index(b"panic recovered")
    print("PASS render panic restores the terminal before reporting an error")


if __name__ == "__main__":
    sys.stdout.reconfigure(line_buffering=True)
    faulthandler.dump_traceback_later(240, repeat=True)
    if "--panic-probe" in sys.argv:
        check_panic()
    with tempfile.TemporaryDirectory(prefix="borrowmap-pty-") as temp:
        base = Path(temp).resolve()
        main(base)
        guided_examples(base)
        click_actions(base)
        marked_edits(base)
        confirmations(base)
