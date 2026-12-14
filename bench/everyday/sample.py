"""Isolated materialization of a compiler-only reference case and its hints."""

import json
import subprocess as sp
import time

OWN = set(
    """E0382 E0505 E0507 E0508 E0509 E0106 E0261 E0309 E0310 E0311 E0373 E0477 E0491 E0515 E0521 E0581 E0597 E0621 E0700 E0716 E0381 E0384 E0499 E0500 E0501 E0502 E0503 E0506 E0524 E0594 E0596 E0713""".split()
)


def check(cwd, args):
    t = time.monotonic()
    proc = sp.run(
        ["cargo", "check", "--offline", "--locked", "--message-format=json", *args],
        cwd=cwd,
        capture_output=True,
        timeout=300,
    )
    dt = time.monotonic() - t
    assert proc.returncode in (0, 101), proc.stderr[-500:]
    errors = []
    for line in proc.stdout.splitlines():
        obj = json.loads(line)
        if obj["reason"] != "compiler-message":
            continue
        m = obj["message"]
        if m["level"] == "error":
            errors.append(m)
    if proc.returncode and not errors:
        raise RuntimeError(proc.stderr[-2000:].decode())
    return dt, errors


def ownership(m):
    return (
        (m["code"] or {}).get("code") in OWN
        or "lifetime may not live long enough" in m["message"]
        or "cannot be sent between threads safely" in m["message"]
    )


def causes(m):
    s = next((p for p in m["spans"] if p["is_primary"]), m["spans"][0])
    return [s["file_name"], s["line_start"], s["column_start"], (m["code"] or {}).get("code", "")]


def hints(messages):
    for i, m in enumerate(messages):
        for child in m["children"]:
            spans = [s for s in child["spans"] if s.get("suggested_replacement") is not None]
            if spans:
                yield i, spans


def substitute(data, mutation):
    start, prev = mutation["offset"], mutation["before"].encode()
    assert data[start : start + len(prev)] == prev
    return data[:start] + mutation["after"].encode() + data[start + len(prev) :]


def trial(cwd, args, mutation):
    file = cwd / mutation["file"]
    good = file.read_bytes()
    changed = substitute(good, mutation)
    out = dict(mutation)
    files = {file: good}
    try:
        file.write_bytes(changed)
        dt, errors = check(cwd, args)
        if not errors or not all(ownership(m) and m["spans"] for m in errors):
            return None
        out.update(
            seconds=round(dt, 4),
            errors=[causes(m) for m in errors],
            reference=good.splitlines()[mutation["line"] - 1].decode(),
            hints=[],
        )
        cache = {}
        for i, spans in hints(errors):
            updates = {}
            edits = []
            record = dict(error=i, mark=spans[0]["suggestion_applicability"], edits=edits)
            out["hints"].append(record)
            for s in sorted(spans, key=lambda x: -x["byte_start"]):
                path = (cwd / s["file_name"]).resolve()
                if (
                    not path.is_relative_to(cwd.resolve())
                    or path.suffix != ".rs"
                    or not path.is_file()
                ):
                    record["status"] = "external"
                    break
                if path not in files:
                    files[path] = path.read_bytes()
                d = updates.get(path, path.read_bytes())
                a, b, rep = s["byte_start"], s["byte_end"], s["suggested_replacement"]
                edits.append([s["file_name"], a, b, rep])
                updates[path] = d[:a] + rep.encode() + d[b:]
            if "status" in record:
                continue
            key = repr(edits)
            # If the hint exactly restores the already compiled package, the
            # input bytes are identical. Its baseline check is the proof.
            if updates.get(file) == good and len(updates) == 1:
                cache[key] = []
            if key not in cache:
                for p, d in updates.items():
                    p.write_bytes(d)
                _, problems = check(cwd, args)
                for p in updates:
                    p.write_bytes(changed if p == file else files[p])
                cache[key] = [causes(m) if m["spans"] else ["", 0, 0, ""] for m in problems]
            record["status"] = "ok" if not cache[key] else "rejected"
            record["restores"] = updates.get(file) == good and len(updates) == 1
            record["remaining"] = cache[key]
        return out
    finally:
        for p, d in files.items():
            p.write_bytes(d)
