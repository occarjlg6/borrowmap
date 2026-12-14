"""Independent, conservative estimates from changed Rust tokens.

Only the original/replacement text from replayed byte edits is an input.
Never consume a repair's title, declared class, risk, tier, family or cost.
The estimate is a proxy for edit shape, not semantics or runtime expense.
"""
from collections import Counter
import re

BORROW, MOVE, SIGNATURE, STRUCTURE, COPY, DESIGN, UNRATED = range(7)
_TOKEN = re.compile(r'//[^\n]*|/\*.*?\*/|b?"(?:[^"\\]|\\.)*"|::|->|\w+|[^\s]', re.S)
_COPY = frozenset('clone cloned to_string to_owned to_vec to_path_buf'.split())
_MECHANICAL = frozenset('iter iter_mut into_iter as_mut as_ref as_deref as_deref_mut mut ref'.split())


def tokens(text):
    return [t for t in _TOKEN.findall(text) if not t.startswith(('//', '/*'))]


def copies(ts):
    return sum(a in {'.', '::'} and b in _COPY and c == '(' for a, b, c in zip(ts, ts[1:], ts[2:]))


def measure(edits):
    """Return rank and whether new explicit copies were observed.

    This scores the textual delta, after the caller validates offsets. Swaps
    compare both whole lines and the tokens of multi-part same-line changes.
    Ambiguous rewrites get no credit against a known reference.
    """
    edits = sorted(edits, key=lambda e: (e.get('file', ''), e.get('start', 0)))
    before = '\n'.join(e['before'] for e in edits)
    after = '\n'.join(e['replacement'] for e in edits)
    a, b = tokens(before), tokens(after)
    old, new = Counter(a), Counter(b)
    additions = set(new - old)
    changes = additions | set(old - new)
    adds_copy = copies(b) > copies(a)
    if old == new:
        # Even two let bindings can have a meaningful drop order.
        return UNRATED, adds_copy
    if {'Arc', 'Rc', 'scope', 'Box', 'spawn'} & additions:
        return DESIGN, adds_copy
    if adds_copy:
        return COPY, True
    if {'take', 'entry', 'split_at_mut', 'get_disjoint_mut', 'retain', 'get_or_insert_with',
        'replace', 'drain', 'unwrap', 'expect'} & additions:
        return STRUCTURE, False
    if 'fn' in a + b or '->' in a + b or "'" in changes or 'self' in changes and '&' in changes:
        return SIGNATURE, False
    if 'drop' in additions or 'move' in additions and '|' not in changes:
        return MOVE, False
    if changes and changes <= _MECHANICAL | {'(', ')', '.', '&', '*'}:
        return BORROW, False
    if 'String' in a and 'str' in b or 'Vec' in a and '[' in b:
        return SIGNATURE, False
    if changes <= {'{', '}'}:
        return MOVE, False
    return UNRATED, False


def classify(edits):
    return measure(edits)[0]
