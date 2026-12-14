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
