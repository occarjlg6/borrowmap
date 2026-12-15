"""Write the guide's example projects to a new directory without running them."""

import argparse
from pathlib import Path
import re


GUIDE = Path(__file__).with_name("README.md")
# Only explicitly named source and manifest fences can create project files.
# Reject other paths, including absolute paths, parent traversal and extra files.
FILE = re.compile(
    r"^\*\*`([a-z][a-z0-9_]*)/((?:[a-z][a-z0-9_]*/)?(?:Cargo\.toml|src/(?:main|lib)\.rs))`\*\*\n\n"
    r"```(?:toml|rust[^\n]*)\n(.*?)^```$",
    re.MULTILINE | re.DOTALL,
)


def projects(guide: str) -> dict[str, dict[str, str]]:
    result = {}
    for name, path, source in FILE.findall(guide):
        files = result.setdefault(name, {})
        if path in files:
            raise ValueError(f"Duplicate tutorial file {name}/{path}")
        files[path] = source
    for name, files in result.items():
        if "Cargo.toml" not in files:
            if len(files) != 1 or not next(iter(files)).startswith("src/"):
                raise ValueError(f"Missing workspace manifest for {name}")
            files["Cargo.toml"] = (
                f'[package]\nname = "{name}"\nversion = "0.1.0"\n'
                'edition = "2021"\npublish = false\n\n[workspace]\n'
            )
    if not result:
        raise ValueError("No named projects in the guide")
    return result


def write(target: Path) -> int:
    guide = GUIDE.read_text(encoding="utf-8")
    examples = projects(guide)
    (script,) = re.findall(r"^```python\n(.*?)^```$", guide, re.MULTILINE | re.DOTALL)
    target.mkdir()  # Never merge into a checkout or overwrite someone's work.
    (target / ".gitignore").write_text("target/\n", encoding="utf-8", newline="\n")
    (target / "README.md").write_text(guide, encoding="utf-8", newline="\n")
    (target / "inspect_report.py").write_text(script, encoding="utf-8", newline="\n")
    for name, files in examples.items():
        for path, source in files.items():
            dest = target / name / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(source, encoding="utf-8", newline="\n")
    return len(examples)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="New directory in an existing parent")
    target = parser.parse_args().directory
    try:
        count = write(target)
    except FileExistsError:
        parser.error(f"{target} already exists. Choose a new directory.")
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(f"Wrote {count} practice projects to {target}. Many start with intentional errors.")
    print("Start in the greeting directory and run cargo borrowmap -- --offline.")


if __name__ == "__main__":
    main()
