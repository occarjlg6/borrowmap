"""Conservative comparisons across reconstructed, source-owning challenges."""
from safety import run as safety

# C48b is generated and deliberately read-only. C47 is clean under
# its default target selection. Do not equate this set with the reviewer's.
ELIGIBLE = sorted([*safety.EXPECTED, *safety.controls.UNRESOLVED,
                   *safety.controls.WORKSPACES, 'C45d', 'C55'])


def summarize(rows):
    comparable = [r for r in rows if r['matched'] and not r['unsupported']
                  and not r.get('cross_document')]
    return dict(cases=len(rows), matched=sum(r['matched'] for r in rows),
                comparable=len(comparable), with_edit=sum(bool(r['edits']) for r in comparable),
                offered=sum(r['offered'] for r in comparable),
                same_after=sum(r['offered'] and r['after_sha256'] in r['edits'] for r in comparable))


def pooled(panel):
    """Use every observed inline quick fix on a matching input and server.

    Older observations contribute editor actions only. BorrowMap's proposed
    bytes always come from the selected build. A failed query cannot establish
    that there were no suggestions.
    """
    rows = {r["id"]: dict(r) for r in panel["rows"]}
    safety.require(len(rows) == len(panel["rows"]), "Duplicate editor comparison")
    for extra in panel.get("editor_repeats", []):
        safety.require(panel["version"] == extra["version"], "Editor version changed")
        safety.require(sorted(r["id"] for r in extra["rows"]) == sorted(rows),
                       "Different editor inputs")
        for old in extra["rows"]:
            row = rows[old["id"]]
            safety.require(row["input"] == old["input"] and row["code"] == old["code"],
                           "Editor source or diagnostic changed")
            row["matched"] = row["matched"] and old["matched"] and old["ranges"] > 0
            row["unsupported"] += old["unsupported"]
            row["edits"] = sorted(set(row["edits"]).union(old["edits"]))
    return list(rows.values())


def combine(primary, observations):
    """Keep individual observations available for independent rescoring."""
    safety.require(not primary.get("editor_repeats"), "Expected an individual measurement")
    columns = ("id", "input", "code", "matched", "ranges", "edits", "unsupported")
    extra = []
    for panel in observations:
        safety.require(not panel.get("editor_repeats"), "Use separate editor observations")
        extra.append(dict(version=panel["version"], rows=[
            {k: row[k] for k in columns} for row in panel["rows"]
        ]))
    combined = dict(primary, editor_repeats=extra)
    combined["counts"] = summarize(pooled(combined))
    return combined


def behavior_without_edits(previous, current, actions):
    """Count evidence where both comparators returned no structured edit.

    Join on the source digest. Only include matched, fully comparable LSP
    observations. In particular, an unsupported editor command is unknown.
    A changed identifier or different formatting earns no extra credit.
    """
    from safety.history import OUTPUTS

    def index(data):
        rows = [r for r in data["rows"] if r["id"] in OUTPUTS]
        safety.require(sorted(r["id"] for r in rows) == OUTPUTS, "Incomplete output comparison")
        return {r["id"]: r for r in rows}

    old, new, editor = map(index, (previous, current, actions))
    result = dict(programs=len(OUTPUTS), comparable=0, no_rustc_edit=0, no_editor_edit=0,
                  neither=0, preserved_before=0, preserved_after=0)
    for key in OUTPUTS:
        a, b, e = old[key], new[key], editor[key]
        safety.require(a["input"] == b["input"] == e["input"], f"{key} input mismatch")
        safety.require(type(a["rustc_has_edit"]) is bool and a["rustc_has_edit"] is b["rustc_has_edit"],
                       f"{key} compiler results changed")
        if not e["matched"] or e["unsupported"] or e.get("cross_document"):
            continue
        safety.require(e["ranges"] > 0 and b["offered"] == e["offered"], f"{key} action mismatch")
        if b["offered"]:
            safety.require(e["after_sha256"] == b["after_sha256"], f"{key} replay mismatch")
        result["comparable"] += 1
        result["no_rustc_edit"] += not b["rustc_has_edit"]
        result["no_editor_edit"] += not e["edits"]
        if not b["rustc_has_edit"] and not e["edits"]:
            result["neither"] += 1
            result["preserved_before"] += a["offered"] and a["outcome"] == "preserved"
            result["preserved_after"] += b["offered"] and b["outcome"] == "preserved"
    return result
