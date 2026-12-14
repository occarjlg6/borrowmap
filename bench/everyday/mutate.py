"""Generate changes without seeing compiler suggestions or BorrowMap output."""

import hashlib
import pathlib
import re
from collections import defaultdict

# Regexes just propose edits. Parsing, type checking and diagnostic validation
# happen with the real compiler. In particular inactive cfg branches drop out.
PATTERNS = [
    ("clone", r"(\.clone\(\))", "", 4),
    ("loop", r"\bfor\b[^;{}\n]*?\bin\s+(&)(?=[\w(])", "", 0),
    ("iter", r"(\.iter\(\))", ".into_iter()", 0),
    ("as_ref", r"(\.as_ref\(\))", "", 0),
    ("call", r"\b\w+\s*\((?:[^(),;\n]*,)*\s*(&)(?=\w)", "", 0),
    ("closure", r"\b(move\s+)(?=\|)", "", 1),
]


def number(x):
    return int.from_bytes(hashlib.sha256(x.encode()).digest()[:8], "big")


def is_call(src, a):
    # Exclude signatures, closures receiving a borrowed pattern and receivers.
    prefix = src[max(0, a - 256) : a]
    return not (
        re.search(r"\bfn\s+\w+[^{};()]*\([^()]*$", prefix)
        or re.match(r"&(?:mut\s+)?self\s*[,)]", src[a : a + 60])
    )


def proposals(root: pathlib.Path, name: str):
    groups = defaultdict(list)
    for path in sorted((root / "src").rglob("*.rs")):
        file = str(path.relative_to(root))
        if "/tests/" in file or file.endswith("/tests.rs"):
            continue
        data = path.read_bytes()
        src = data.decode()

        def add(kind, a, b, after, cost):
            offset = len(src[:a].encode())
            line = src.count("\n", 0, a) + 1
            id_ = hashlib.sha256(f"{name}:{file}:{offset}:{kind}".encode()).hexdigest()[:16]
            groups[kind].append(
                dict(
                    id=id_,
                    kind=kind,
                    crate=name,
                    file=file,
                    line=line,
                    offset=offset,
                    before=src[a:b],
                    after=after,
                    cost=cost,
                )
            )

        for kind, pattern, replacement, cost in PATTERNS:
            for m in re.finditer(pattern, src):
                a, b = m.span(1)
                row = src[src.rfind("\n", 0, a) + 1 : b]
                if "//" not in row and (kind != "call" or is_call(src, a)):
                    add(kind, a, b, replacement, cost)
        # Keep the lexical scope. Demand one statement per line and matching
        # indentation. The compiler drops syntactically invalid changes.
        swap = r"(?m)^([ \t]+)([^\s{};/][^{};\n]*;)(\n)\1([^\s{};/][^{};\n]*;)$"
        for m in re.finditer(swap, src):
            indent, first, nl, second = m.groups()
            if first.startswith(("use ", "mod ", "pub ")) or second.startswith(
                ("use ", "mod ", "pub ")
            ):
                continue
            add("swap", *m.span(), indent + second + nl + indent + first, 1)
    for k in groups:
        groups[k].sort(key=lambda x: number(x["id"]))
    return dict(groups)
