"""Independent, conservative estimates from changed Rust tokens.

Only the original/replacement text from replayed byte edits is an input.
Never consume a repair's title, declared class, risk, tier, family or cost.
The estimate is a proxy for edit shape, not semantics or runtime expense.
"""
from collections import Counter
import re

RUBRIC = "changed-tokens-v2"
BORROW, MOVE, SIGNATURE, STRUCTURE, COPY, DESIGN, UNRATED = range(7)
_TOKEN = re.compile(r'//[^\n]*|/\*.*?\*/|(?:b|c)?r(?P<hash>\#*)".*?"(?P=hash)|(?:b|c)?"(?:[^"\\]|\\.)*"|::|->|\w+|[^\s]', re.S)
_COPY = frozenset('clone cloned to_string to_owned to_vec to_path_buf'.split())
_MECHANICAL = frozenset('iter iter_mut into_iter as_mut as_ref as_deref as_deref_mut mut ref'.split())


def tokens(text):
    return [m[0] for m in _TOKEN.finditer(text) if not m[0].startswith(('//', '/*'))]


def copies(ts):
    return sum(a in {'.', '::'} and b in _COPY and c == '(' for a, b, c in zip(ts, ts[1:], ts[2:]))


def extraction(edits):
    # A local extraction replaces exactly the extracted expression, once,
    # within the same file. This can change evaluation order. It costs a
    # structural edit even when the new binding has a reassuring name.
    if len(edits) != 2 or edits[0].get('file') != edits[1].get('file'):
        return False
    first, second = edits
    added = tokens(first['replacement'])
    expr = tokens(second['before'])
    name = tokens(second['replacement'])
    if len(name) != 1 or not expr or not name[0].isidentifier():
        return False
    return (not first['before'].strip() and
            added == ['let', *name, '=', *expr, ';'])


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
    if len(edits) == 2 and edits[0].get('file') == edits[1].get('file') and a == b == ['*']:
        # Moving only the dereference can materialize a value earlier.
        return STRUCTURE, False
    if old == new:
        # Even two let bindings can have a meaningful drop order.
        return UNRATED, adds_copy
    if {'Arc', 'Rc', 'scope', 'Box', 'spawn'} & additions:
        return DESIGN, adds_copy
    if adds_copy:
        return COPY, True
    if extraction(edits):
        return STRUCTURE, False
    if 'take' in a and 'take' in b and b == ['.', 'take', '(', ')'] and len(a) == 6 and (
        a[0].isidentifier() and a[1:] == [*b, ';']
    ):
        return STRUCTURE, False
    if {'Send', 'Sync'} & additions and '+' in additions:
        return SIGNATURE, False
    if {'take', 'copied', 'entry', 'split_at_mut', 'get_disjoint_mut', 'retain', 'get_or_insert_with',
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
