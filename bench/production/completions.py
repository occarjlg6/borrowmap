"""Exercise a real Tab key in clean, interactive Bash and Zsh sessions."""
import argparse
import os
from pathlib import Path
import shutil
import sys
import tempfile


CASES = [
    ("un", "undo"),
    ("apply --dr", "apply --dry-run"),
    ("--veri", "--verify-tests"),
    ("--verify-tests --test-scope af", "--verify-tests --test-scope affected"),
    ("help pro", "help profiles"),
    ("clean --al", "clean --all"),
    ("clean --all --for", "clean --all --forget-undo"),
    ("audit --matrix --max-co", "audit --matrix --max-configs"),
]


def exercise(binary, root):
    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "cli/tests"))
    from tui import Session

    (root / "cargo-borrowmap").symlink_to(binary)
    # Isolate shell startup files without changing which toolchain Cargo uses.
    homes = {key: os.environ.get(key, str(Path.home() / default))
             for key, default in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")]}
    for name, options in (("bash", ["--noprofile", "--norc"]), ("zsh", ["-f"])):
        shell = shutil.which(name)
        if not shell:
            raise SystemExit(f"Install {name} to run the interactive completion check.")
        with Session(root, argv=[shell, *options, "-i"], size=(135, 28), HOME=str(root),
                     ZDOTDIR=str(root), PATH=str(root) + os.pathsep + os.environ["PATH"], **homes) as ui:
            # Source the actual Cargo adapter. Replace cargo only afterwards
            # so accepting an undo or cleaning command can never execute it.
            ui.send(f"source <(cargo borrowmap completions {name}); "
                    "cargo() { printf 'ACCEPTED[%s]\\n' \"$*\"; }; echo loaded_$((10+1))\r")
            ui.wait("loaded_11", 15)
            for typed, expected in CASES:
                ui.send("cargo borrowmap " + typed + "\t\r")
                ui.wait("ACCEPTED[borrowmap " + expected + "]", 5)
            ui.send("exit\r")
            ui.done(0, screen=False)
        print(name, len(CASES), "Tab completions passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    if not __debug__ or os.name != "posix":
        parser.error("Use a POSIX host and enable Python assertions")
    with tempfile.TemporaryDirectory(prefix="borrowmap-shell-") as temp:
        exercise(args.binary.resolve(strict=True), Path(temp).resolve())
