"""Build the optional offline reader and ZIP from trusted tutorial sources."""

import argparse
import base64
from html import escape
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import zipfile

from lxml import html
from pygments import highlight
from pygments.formatters import HtmlFormatter
from pygments.lexers import get_lexer_by_name


HERE = Path(__file__).parent.resolve()
CLI = HERE.parents[1] / "cli"
WEB = CLI / "web"
GUIDE = CLI / "README.md"


def read(path):
    return path.read_text(encoding="utf-8")


def archive(directory, name):
    """Package only untouched files extracted from the guide, before running Cargo."""
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as z:
        for path in sorted(directory.rglob("*")):
            if path.is_file():
                relative = path.relative_to(directory)
                if path.is_symlink() or "target" in relative.parts:
                    raise ValueError(f"Unexpected file in tutorial directory: {relative}")
                info = zipfile.ZipInfo(f"{name}/{relative.as_posix()}")
                info.external_attr = 0o100644 << 16
                z.writestr(info, path.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
    return data.getvalue()


def compact(data):
    # The snapshot is for the viewer only. Never include a workspace path,
    # receipt, file fingerprints, captured build environment or byte edits.
    report = {key: data[key] for key in
              ("audit", "by", "cases", "examined", "ok", "other", "tests", "trace")
              if key in data}
    for case in report["cases"] + report.get("other", []):
        case.pop("suggestions", None)
        for fix in case.get("fixes", []):
            fix["edits"] = [{"file": edit["file"]} for edit in fix["edits"]]
            fix.pop("patch_id", None)
    return report


def capture(binary, root, env):
    flags = {
        "audit": ["audit", "--public", "--verify-tests"],
        "order": ["--verify-tests"],
        "stockroom": ["--verify-tests", "--html", "--", "--workspace", "--all-features"],
    }.get(root.name, [])
    if "--" not in flags:
        flags.append("--")
    result = subprocess.run([binary, *flags, "--offline"], cwd=root, env=env,
                            capture_output=True, timeout=180)
    expected = 0 if root.name == "audit" else 1
    if result.returncode != expected:
        raise RuntimeError(f"{root.name}: exit {result.returncode}\n"
                           + result.stderr.decode(errors="replace")[-1500:])
    data = json.loads(read(root / "target/borrowmap/latest.json"))
    if data["schema"] != 4 or not data["cases"]:
        raise ValueError(f"Review the recorded cases for {root.name}")
    report = compact(data)
    report["workspace"] = root.name
    # Some rustc spans contain the path of a library source on the build host.
    text = json.dumps(report, ensure_ascii=False)
    text = re.sub(r'(?:[A-Za-z]:)?/(?:[^"\s\\]+/)*lib/rustlib/src/rust/', '<rust-source>/', text)
    for path in (root.parent.parent, Path.home(), CLI.parent, Path(env.get("RUSTUP_HOME") or Path.home())):
        if len(str(path)) > 1 and json.dumps(str(path))[1:-1] in text:
            raise ValueError(f"Found an unexpected local path in {root.name}")
    print(f"Recorded {root.name}", flush=True)
    return json.loads(text)


def exercises(binary):
    env = dict(os.environ, NO_COLOR="1", CARGO_NET_OFFLINE="true")
    for key in ("CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR",
                "GIT_WORK_TREE", "GIT_DIR", "GIT_INDEX_FILE"):
        env.pop(key, None)
    with tempfile.TemporaryDirectory() as work:
        kit = Path(work) / "borrowmap-practice"
        env["XDG_STATE_HOME"] = str(Path(work) / "state")
        # Always generate the inputs ourselves. No path for importing user reports.
        subprocess.run([sys.executable, CLI / "tutorial.py", kit], check=True)
        roots = sorted(p for p in kit.iterdir() if p.is_dir())
        full = archive(kit, kit.name)
        downloads = {p.name: base64.b64encode(archive(p, p.name)).decode() for p in roots}
        reports = {p.name: capture(binary, p, env) for p in roots}
        choices = outcomes(binary, kit / "greeting", reports["greeting"], env)
        return full, downloads, reports, choices


def viewer():
    """Reuse the actual viewer with recorded times, preview actions and modal controls."""
    template = read(WEB / "index.html")
    app = read(WEB / "view.js")
    start = app.index("  const command = (f)")
    end = app.index("  document.title =", start)
    app = app[:start] + "  const command = f => 'cargo borrowmap show ' + f.number;\n" + app[end:]
    start = app.index("  function age()")
    end = app.index("  if (report.trace", start)
    app = app[:start] + """  $('#age').textContent = 'Recorded example';
  $('#footer').append(code(report.by.command), span('', 'Read only'));
""" + app[end:]
    app = app.replace("theme(matchMedia('(prefers-color-scheme: dark)').matches);",
                      "theme(report.tone === 'dark');")
    app = app.replace("if (comparing && e.key === 'Escape') return toggle();",
                      "if (comparing && e.key === 'Escape') { e.preventDefault(); return toggle(); }")
    app += """
const initial = JSON.parse(document.getElementById('report').textContent).initial;
if (initial) document.querySelectorAll('.option')[initial]?.click();
"""
    app = app.replace("copy(cmd, 'Copy command')", "copy(cmd, 'Copy preview')")
    app = app.replace("No apply command for this choice", "No preview number for this choice")
    template = template.replace("Copy selected apply command", "Copy selected preview command")
    template = template.replace("Run BorrowMap again after editing.", "Preview commands only. Run BorrowMap locally to apply a fix.")
    return template.replace("<!--STYLE-->", read(WEB / "style.css")).replace("<!--APP-->", app)


def script_data(data):
    return json.dumps(data, ensure_ascii=False, separators=(",", ":")).replace("<", "\\u003c")


def outcomes(binary, path, report, env):
    """Observe all three choices, each starting from the same disposable file."""
    source = path / "src/main.rs"
    original = source.read_bytes()
    answers = []
    expected_outputs = ("logging: Ada\ndone: Ada",) * 2 + ("done: Ada\nlogging: Ada",)
    for number, expected in enumerate(expected_outputs, 1):
        source.write_bytes(original)
        if number > 1:
            capture(binary, path, env)
        for command in ([binary, "apply", str(number)], ["cargo", "run", "--quiet", "--offline"]):
            result = subprocess.run(command, cwd=path, env=env, check=True, timeout=120,
                                    capture_output=True, encoding="utf-8")
        if result.stdout.strip() != expected:
            raise ValueError(f"Check the output for greeting fix {number}")
        fix = next(f for f in report["cases"][0]["fixes"] if f.get("number") == number)
        lines = [line for line in fix["patch"].splitlines()[2:] if line.startswith(("-", "+"))]
        if number == 1 and not any("&str" in line for line in lines):
            raise ValueError("Check the first greeting fix")
        answers.append((lines, expected))
    return answers


def demo(choices):
    cards = []
    for i, (lines, output) in enumerate(choices):
        diff = "".join(f'<span class="{"add" if line[0] == "+" else "del"}">{escape(line)}</span>'
                       for line in lines)
        status = "Changed order" if i == 2 else "Order preserved"
        cards.append(f"""<div class="observation" id="choice-{i}" {'' if i == 0 else 'hidden'}>
          <div class="compare">
            <div class="changes"><div class="tag">Changed lines</div><pre>{diff}</pre></div>
            <div class="result"><div class="tag">Program output</div><pre>{escape(output)}</pre>
              <span class="{'fail' if i == 2 else 'pass'}">{status}</span>
            </div>
          </div>
        </div>""")
    return "".join(cards)


def blocks(markdown, reports):
    result = subprocess.run(["pandoc", "-f", "gfm", "-t", "html5", "--no-highlight", "--wrap=none"],
                            input=markdown, capture_output=True, check=True, encoding="utf-8")
    page = html.fragment_fromstring(result.stdout, create_parent="article")
    page.remove(page.find("h1"))
    seen = set()
    formats = {"text": "Output", "sh": "Terminal", "toml": "Cargo", "diff": "Diff", "python": "Python"}
    formatter = HtmlFormatter(nowrap=True)
    for pre in page.findall("pre"):
        lang = pre.get("class", "text").split(",")[0]
        source = pre.text_content()
        label = formats.get(lang, lang.title())
        previous = pre.getprevious()
        actions = ""
        if previous is not None and previous.xpath("./strong/code") and re.fullmatch(
                r"\w+/(?:\w+/)?(?:Cargo\.toml|src/\w+\.rs)", previous.text_content()):
            label = previous.text_content()
            project = label.split("/")[0]
            page.remove(previous)
            if project not in seen:
                report = reports[project]
                seen.add(project)
                finding = report["cases"][0]
                code = finding.get("code") or {"send": "Send", "audit": "Audit"}.get(finding["kind"], "Lifetime")
                actions = f"""<div class="practice">
                    <button class="launch" data-report="{project}">{escape(code)} · Open report →</button>
                    <button class="quiet" data-zip="{project}">Download {project}.zip ↓</button>
                    </div>"""
        lexer = get_lexer_by_name(lang, stripnl=False, ensurenl=False)
        rich = highlight(source, lexer, formatter).rstrip("\n")
        wrapped = html.fragment_fromstring(f"""
            <div class="listing"><div class="bar"><span>{escape(label)}</span>
            <button type="button" class="copy" aria-label="Copy {escape(label)}">Copy</button></div>
            <pre tabindex="0" aria-label="{escape(label)}"><code>{rich}</code></pre>{actions}</div>""")
        if wrapped.find("pre").text_content() != source:
            raise ValueError(f"Highlighting changed {label}")
        page.replace(pre, wrapped)
    if seen != set(reports):
        raise ValueError(f"Unmatched projects {set(reports) ^ seen}")
    for table in page.findall("table"):
        wrap = html.Element("div", {"class": "table", "tabindex": "0", "role": "region",
                                    "aria-label": table.find(".//th").text_content()})
        page.replace(table, wrap)
        wrap.append(table)
    ids = set(page.xpath("//@id"))
    for link in page.xpath("//a/@href"):
        if not link.startswith("#") or link[1:] not in ids:
            raise ValueError(f"Unresolved link {link}")
    return page


def article(page):
    groups = {"install": "First steps", "moves-and-temporaries": "Rust patterns",
              "test-the-behavior": "Project workflows", "match-your-cargo-check": "Reference"}
    items = ['<a href="#start" aria-current="location">Overview</a>']
    for heading in page.findall("h2"):
        dest = heading.get("id")
        if dest in groups:
            items.append(f'<div class="group">{groups[dest]}</div>')
        items.append(f'<a href="#{dest}">{escape(heading.text_content())}</a>')
        if dest == "how-to-run-the-projects":
            items.append('<a href="#find-an-error-code">Find an error code</a>')
    content = "\n".join(html.tostring(element, encoding="unicode") for element in page)
    return "".join(items), content


def render(full, downloads, reports, choices):
    nav, body = article(blocks(read(GUIDE), reports))
    logo = re.search(r'<svg class="brand".*?</svg>', read(WEB / "index.html"), re.S)[0]
    version = re.search(r'^version = "([^"]+)"', read(CLI / "Cargo.toml"), re.M)[1]
    values = {
        "STYLE": read(HERE / "guide.css"), "SCRIPT": read(HERE / "guide.js"),
        "LOGO": logo, "VERSION": escape(version), "NAV": nav, "BODY": body,
        "DEMO": demo(choices), "COUNT": str(len(reports)),
        "DATA": script_data({"viewer": viewer(), "reports": reports,
                             "downloads": {**downloads, "borrowmap-practice": base64.b64encode(full).decode()}}),
    }
    return re.sub(r"<!--([A-Z]+)-->", lambda match: values[match[1]], read(HERE / "index.html"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="BorrowMap built from this checkout")
    parser.add_argument("output", type=Path, help="New directory for the HTML and ZIP")
    args = parser.parse_args()
    if args.output.exists():
        parser.error("Choose a new output directory")
    binary = args.binary.resolve(strict=True)
    full, downloads, reports, choices = exercises(binary)
    document = render(full, downloads, reports, choices)
    args.output.mkdir(parents=True)
    (args.output / "BorrowMap-Handbook.html").write_text(document, encoding="utf-8")
    (args.output / "borrowmap-practice.zip").write_bytes(full)
    print(f"Handbook and {len(reports)} projects written to {args.output}")


if __name__ == "__main__":
    main()
