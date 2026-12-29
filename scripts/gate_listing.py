#!/usr/bin/env python3
"""The per-occurrence listing of `scripts/recount.py` (PLAN R.3 step 0, R.4 "Gate rule"): one row per
problem, missing item and count-only bucket occurrence of the check, with its output seq and time.
The gates diff these rows by text, so a text that rises while another falls is seen. A row holds
the recording, the rule, the column (the counter of the check line it belongs to), the digest of
the text, the position and a short head. `verify` fails when the rows of a recording and column
differ from the check line counts, so no count can move without a row.

`python3 -I scripts/gate_listing.py` runs the self-test on made-up lines.
`python3 -I scripts/gate_listing.py diff FIRST_PARENT.listing.jsonl TRIAL.listing.jsonl` prints the
rows that rose and fell between two listings (the gate diff, PLAN R.4 "Gate rule").

The gate key of a row is (recording, source, rule, column, text digest, page time in ms), counted
per occurrence. The seq (or the tie set of seqs) is shown in a row and never compared: seqs shift
when an earlier entry changes, the page time of a drop or the time of a transcript item does not.
A text that rises while another falls in the same rule and column is seen, the key holds the text.

Limits (the tie limit, ruling 10 of architect-5):
- The drop point knows the page time only. `Ledger::drop_rows` (ledger/mod.rs) takes the rule and the
  block, `drop_strip_row` (called in replay/page.rs `give_strip`) takes the row text, neither gets a
  frame or row index, and window drops come from commits, not from page rows. So a drop that moves
  to another place inside one page time is not seen. It hides no loss: the text is still dropped
  once at the same page time, and the loss columns count by text.
- Several entries often share one page time, a drop then maps to all of them and its row says
  `tie` with the whole seq set, the tool never picks one. The tie count per recording is printed on
  stderr by recount.py next to the row count, so a reader sees how much position is resolved.
"""
import collections, hashlib, json, re

POS = re.compile(r'\[(?:(after) )?seq (\d+|none), time (-?\d+(?:\.\d+)?)\]$')
# problem rule (the text before the first colon, or the whole start of a line) -> check-line counter
RULES = (
    ('no match', 'wrong'), ('order', 'wrong'), ('group rows leave calls', 'wrong'),
    ('resume not followed by a redrawn turn', 'wrong'), ('thinking block of another prompt span', 'wrong'),
    ('end of run, /resume was not followed by a turn', 'wrong'),
    ('duplicate of a gap', 'duplicates'), ('gap duplicates a turn', 'duplicates'), ('duplicate', 'duplicates'),
    ('stale running', 'stale-running'), ('wrong flag', 'wrong-flags'), ('missing flag', 'missing-flags'),
    ('ambiguous flag, an old and a new window fit (wrong flag)', 'wrong-flags'),
    ('ambiguous flag, an old and a new window fit (missing flag)', 'missing-flags'),
    ('missing:', 'missing'),
)
# count-only buckets: the `listed:` name -> the number it must equal on the check line
BUCKETS = ('unverified', 'earlier-version-gaps', 'scrollback-redraw', 'queued-preview-gaps', 'queued-preview-found',
           'pre-start-unproven', 'continued-repeat', 'answers-from-thinking', 'held-before-session', 'gap-copies-no-turn',
           'after-recording-unproven', 'stale-running-unproven', 'held-after-file-end', 'end-contradiction')
EXCLUDED = ('never-drawn', 'group-run', 'after-recording', 'counted-proven-on-screen')
COLUMNS = ('wrong', 'duplicates', 'stale-running', 'wrong-flags', 'missing-flags', 'missing') + BUCKETS \
    + tuple('missing-left-out/' + k for k in EXCLUDED)


def is_listing_line(line):
    return line.startswith('listed:')


def digest(text):
    return hashlib.sha1(' '.join(text.split()).encode()).hexdigest()[:16]


FIELDS = re.compile(r' fields (\S+) to (\S+)$')

def split_fields(line):
    """(line without its closing `fields <from> to <to>` part, (from, to) or None) (PLAN P1d after-end half)."""
    m = FIELDS.search(line)
    return (line[:m.start()], (m[1], m[2])) if m else (line, None)

def position(line):
    """(text without the position, after-flag, seq, time) of a line, None when it has none."""
    m = POS.search(line)
    if not m:
        return line, None, None, None
    seq = None if m[2] == 'none' else int(m[2])
    return line[:m.start()].rstrip(), bool(m[1]), seq, float(m[3])


def rule_of(line):
    for rule, column in RULES:
        if line.startswith(rule) and (rule.endswith(':') or line[len(rule):len(rule) + 1] in (':', ' ', ',')):
            return rule.rstrip(':'), column
    return None, None


def row(rec, source, rule, column, body, after, seq, time):
    return dict(rec=rec, source=source, rule=rule, column=column, digest=digest(body), seq=seq,
                after=after, time=time, head=' '.join(body.split())[:60])


def timeline(turns_path):
    """(ms, seq) of every entry of turns.jsonl, in file order."""
    out = []
    with open(turns_path, errors='replace') as fh:
        for line in fh:
            if line.strip():
                d = json.loads(line)
                out.append((round(d['time'] * 1000), d['seq']))
    return out


def place(entries, ms):
    """Where a drop at `ms` stands: the seqs of the entries at the latest time not after it. One seq
    is the position, several are a tie and the tool never picks one, none means before every entry."""
    before = [e for e in entries if e[0] <= ms]
    if not before:
        return []
    last = max(t for t, _ in before)
    return sorted(s for t, s in before if t == last)


# Q17: a recording whose early part has no transcript on disk counts in the gates only from a cut on.
# The anchor is the first typed prompt of the session whose transcript exists, proven by identity: in the
# frozen copy of that transcript it is the typed prompt (user line, string content, no compact summary, no
# meta line) with the smallest stamp, of the session, and its whole text (digest only, it is a real prompt)
# stands there once, once in the frozen prompt log (history.jsonl, any session: a continued session is logged
# under the old id) and once in the output as a user row. Anything else fails loud (CutError), no fallback.
# The cut time is the earliest stamp of the transcript mapped through the anchor: anchor cast time minus
# (anchor stamp - earliest stamp). The cast clock is clamped, so that real span is at most as long in cast
# time: the cut lies at or before the true start, it takes less, never more. The cut seq is the anchor's seq.
# Both move with every converter, so they are derived per conversion from the turns file.
# A check row is cut (listed in the column `no-transcript`) only when its own output seq is below the cut seq
# AND its entry time is known and below the cut time: rows between the cut time and the anchor stay counted.
# A row with no time or no own seq stays counted, an unknown position is doubt. It is taken out of the check
# line and the lossy counts by the same amount, so the counters and the rows still reach each other. Gauge
# (loss) rows are never cut, they count against us. A `missing:` row carries the seq of the item it follows
# (its anchor), not its own: it is never cut. The seq is the output item seq, never a transcript index.
BOUNDARY = {'0to19ot': dict(role='user', digest='fa542aa8a3459b00', session='c0ed4aed')}
# the frozen copies the anchor was proven on, kept outside the repo
HISTORY_SHA256 = '9465bc4d173a4c65cd2c9c2e575fad8c4fc22f6a965d2a7ec8bc55e569043bda'
TRANSCRIPT_SHA256 = 'ab8dc211ebe7d093d1267e84cadec1240b1d783014dee391134441cc0dda271d'


class CutError(Exception):
    """The anchor of a cut recording is not proven by the transcript, the prompt log and the output."""


def boundary_of(name):
    return next((b for key, b in BOUNDARY.items() if key in name), None)

def cut_of(name):
    """The boundary a recording counts from, None when it has no cut."""
    return boundary_of(name)

def _frozen(path, sha256):
    raw = open(path, 'rb').read()
    if hashlib.sha256(raw).hexdigest() != sha256:
        raise CutError(f'{path}: not the frozen copy (sha256 {sha256[:12]}...), the anchor is proven on that copy only')
    return raw.decode(errors='replace').splitlines()

def read_history(path, sha256=HISTORY_SHA256):
    """(digest of the whole prompt, session id) of every entry of the frozen prompt log."""
    return [(digest(d.get('display') or ''), d.get('sessionId') or '') for d in map(json.loads, filter(str.strip, _frozen(path, sha256)))]

def _stamp(d):
    import datetime
    return datetime.datetime.fromisoformat(d['timestamp'].replace('Z', '+00:00')).timestamp() if d.get('timestamp') else None

def parse_transcript(lines):
    """(typed prompts as (stamp, digest, session id) in stamp order, earliest stamp of any line) of a transcript."""
    prompts, stamps = [], []
    for l in filter(str.strip, lines):
        d = json.loads(l)
        t = _stamp(d)
        if t is not None:
            stamps.append(t)
        content = (d.get('message') or {}).get('content')
        if d.get('type') == 'user' and isinstance(content, str) and not d.get('isCompactSummary') and not d.get('isMeta') and t is not None:
            prompts.append((t, digest(content), d.get('sessionId') or ''))
    return sorted(prompts), min(stamps, default=None)

def read_transcript(path, sha256=TRANSCRIPT_SHA256):
    return parse_transcript(_frozen(path, sha256))

def derive_cut(name, turns, history=(), transcript=None, cast_start=None):
    """(cut seq, cut time, anchor time, header place) of this conversion, None for a recording with no cut. The cut
    time is the earlier of two places of the transcript's earliest stamp: mapped back from the anchor row, and by
    the cast-header clock (earliest stamp minus the cast start). Either can lie late, the earlier never takes more."""
    b = boundary_of(name)
    if b is None:
        return None
    if transcript is None or not transcript[0]:
        raise CutError(f'{name}: no frozen transcript to prove the anchor on')
    if cast_start is None:
        raise CutError(f'{name}: no cast header start to place the earliest stamp by')
    prompts, earliest = transcript
    first, typed = prompts[0], [p for p in prompts if p[1] == b['digest']]
    if first[1] != b['digest'] or not first[2].startswith(b['session']) or len(typed) != 1:
        raise CutError(f'{name}: the anchor {b["digest"]} is not the only, first typed prompt of session {b["session"]} '
                       f'in the transcript (first {first[1]} of {first[2][:8]}, typed {len(typed)} times)')
    logged = [s for d, s in history if d == b['digest']]
    if len(logged) != 1:
        raise CutError(f'{name}: the anchor {b["digest"]} is in the prompt log {len(logged)} times, it must be once')
    hit = [t for t in turns if t.get('role') == b['role'] and digest(t.get('text') or '') == b['digest']]
    if len(hit) != 1 or hit[0].get('time') is None:
        raise CutError(f'{name}: the anchor row ({b["role"]} {b["digest"]}) is in the output {len(hit)} times, it must be once with a time')
    header = round(earliest - cast_start, 3)   # cast times carry milliseconds
    return hit[0]['seq'], min(hit[0]['time'] - (first[0] - earliest), header), hit[0]['time'], header

SESSION_LINE = re.compile(r'session start (\S+) (-?\d+\.\d+)')

def is_session_line(line):
    """A line the check prints per session of its transcript (PLAN P1d), no problem line."""
    return bool(SESSION_LINE.fullmatch(line)) or line.startswith('items without a session id: ')

def session_start(name, lines, cut_time):
    """(start, start minus cut time) the check gives the cut session of `name`. It must be there once and not before
    the cut, else the check filters on another start than the cut and that fails loud."""
    b = boundary_of(name)
    starts = [float(m[2]) for l in lines if (m := SESSION_LINE.fullmatch(l)) and m[1] == b['session'][:8]]
    if len(starts) != 1:
        raise CutError(f'{name}: the check prints the start of session {b["session"]} {len(starts)} times, it must be once')
    diff = round(starts[0] - cut_time, 3)
    if diff < 0:
        raise CutError(f'{name}: the check starts session {b["session"]} at {starts[0]:.3f}, {-diff:.3f} s before the cut {cut_time:.3f}')
    return starts[0], diff

def read_turns(path):
    with open(path, errors='replace') as f:
        return [json.loads(l) for l in f if l.strip()]

def _known_before(x, limit):
    return x.get('time') is not None and x['time'] < limit

def before_cut(r, x):
    """True when the check row x of result r lies before its cut: an own output seq below the derived cut and a known time below the boundary time."""
    if cut_of(r['name']) is None:
        return False
    if r.get('cut_seq') is None:
        raise CutError(f'{r["name"]}: a cut recording without its derived cut')
    return not x.get('after') and x.get('seq') is not None and x['seq'] < r['cut_seq'] and _known_before(x, r['cut_time'])

def _less(line, column, n):
    """The check or lossy line `line` with the counter of `column` lowered by n, never below 0."""
    if column.startswith('missing-left-out/'):
        k = re.escape(column.split('/', 1)[1])
        m = re.search(r'(?<![\w-])' + k + r' (\d+)', line)
    else:
        m = re.search(r'(?<![\w-])' + re.escape(column) + r' (\d+)', line)
    if not m:
        return line
    v = max(0, int(m.group(1)) - n)
    return line[:m.start()] + m.group(0).replace(m.group(1), str(v), 1) + line[m.end():]

def apply_cut(results):
    """Every cut recording: rows before the cut go to `no-transcript`, the check line counts and the
    lossy counts lose them, and the number travels as `cut N` per recording."""
    for r in results:
        if cut_of(r['name']) is None:
            continue
        if r.get('cut_seq') is None:
            raise CutError(f'{r["name"]}: a cut recording without its derived cut')
        p = r['cut_proof']
        lo, hi = sorted((p['time'] - p['span'], p['header']))
        # a problem row between the two places of the earliest stamp: whether its session's transcript holds it is not known.
        # A scroll-back redraw row asks nothing of the transcript (its holder is in the output): left out, counted.
        window = [x for x in r.get('listing') or [] if x['source'] == 'check' and not x.get('after') and x.get('seq') is not None
                  and x['seq'] < r['cut_seq'] and x.get('time') is not None and lo <= x['time'] < hi]
        between = [x for x in window if x['column'] != 'scrollback-redraw']
        r['window_redraw'] = len(window) - len(between)
        if between:
            raise CutError(f'{r["name"]}: {len(between)} check rows lie between the two places of the earliest stamp '
                           f'({lo:.3f} to {hi:.3f}), first seq {between[0]["seq"]} time {between[0]["time"]}')
        moved = collections.Counter()
        for x in r.get('listing') or []:
            if x['source'] == 'check' and before_cut(r, x):
                moved[x['column']] += 1
                x['column'] = 'no-transcript'
                x['cut'] = True
        if moved:
            r['line'] = _less_all(r['line'], moved)
            r['lossy'] = [_less_all(l, moved) for l in r['lossy']]
            def own(line):
                _, after, seq, time = position(line)
                return dict(after=after, seq=seq, time=time)
            r['problems'] = [q for q in r.get('problems') or [] if not before_cut(r, own(q))]
        r['cut'] = sum(moved.values())
        uncredit_before_session(r)
        unchecked_before_session(r)

def read_coverage(path, entries):
    """The coverage dump rows (prompts, answer parts, calls) with the time of their holder row, digest only."""
    at = {seq: ms / 1000 for ms, seq in entries}
    out = []
    with open(path, errors='replace') as fh:
        for line in fh:
            if line.strip():
                d = json.loads(line)
                out.append(dict(at=d['at'], kind=d['kind'], how=d['how'], fold=d.get('fold', False), seq=d.get('seq'), time=d['time'],
                                holder_time=at.get(d.get('seq')), digest=digest((d.get('name') or '') + ' ' + (d.get('text') or ''))))
    return out


# every kind of the coverage dump -> the matched count of the check line it is credited in, None for no count
KIND_COUNT = {'prompt': 'prompts', 'answer': 'answers', 'call': 'tools', 'notice': 'tools', 'thinking': None}


class UnknownKind(CutError):
    """A coverage kind the gate has no count rule for: no credit of it can be checked."""


def count_of(kind):
    if kind not in KIND_COUNT:
        raise UnknownKind(f'coverage kind {kind!r} has no count rule in KIND_COUNT')
    return KIND_COUNT[kind]


def counts():
    """The matched counts of the check line, each once."""
    return sorted({n for n in KIND_COUNT.values() if n})


# the parts of the refused line, each with its own `listed: refused-<part>:` rows (PLAN P1d part 2 and its after-end half)
REFUSED_PARTS = ('before-session', 'after-recording')

class UnknownPart(CutError):
    """A part of the refused line the gate cannot read: its rows cannot be checked."""

def parse_refused(lines):
    """The counts by part of the one `refused` line of a check run, None when there is not exactly one."""
    got = [l for l in lines if l.startswith('refused ')]
    if len(got) != 1:
        return None
    words = got[0][len('refused '):].split()
    pairs = list(zip(words[::2], words[1::2]))
    if len(words) % 2 or any(k not in REFUSED_PARTS or not n.isdigit() for k, n in pairs):
        raise UnknownPart(f'refused line with an unknown or unread part: {got[0]}')
    return {k: int(n) for k, n in pairs}

def parse_moved(lines):
    """The counts of the one `moved pairings K changed fates F changed items I passes P` line of a check run (PLAN P1d after-end
    half), None when there is not exactly one."""
    got = [l for l in lines if l.startswith('moved pairings ')]
    if len(got) != 1:
        return None
    m = re.fullmatch(r'moved pairings (\d+) changed fates (\d+) changed items (\d+) passes (\d+)', got[0])
    if not m:
        raise UnknownPart(f'moved pairings line with an unknown or unread part: {got[0]}')
    return dict(pairings=int(m[1]), fates=int(m[2]), items=int(m[3]), passes=int(m[4]))

def _matched(line, name):
    m = re.search(r'(?<![\w-])' + name + r' (\d+)/(\d+)', line)
    return (int(m[1]), int(m[2]), m) if m else (0, 0, None)

def uncredit_before_session(r):
    """P1c: an item of the cut session (item time at or after the cut time) held by a row drawn before its session
    (holder time below the cut time) is no credit. It becomes a row of its own listed column `held-before-session`
    (appended to the check line, missing does not move): a guard that must reach 0 once the check refuses such holders. A turn-held item leaves the matched count of its kind (a folded call is its own item
    and counts 1), a gap-held item is in no matched count. The dump holds prompts, answer parts, calls, notices and
    thinking (P1d), each counted by KIND_COUNT: a notice leaves tools, thinking leaves no count. Results stay outside."""
    cov = r.get('coverage')
    if cov is None:
        raise CutError(f'{r["name"]}: a cut recording without its coverage dump, its credits cannot be checked against the cut')
    held = []
    for c in cov:
        if c['how'] not in ('turn', 'gap') or c['time'] < r['cut_time']:
            continue
        if c.get('seq') is None or c.get('holder_time') is None:
            raise CutError(f'{r["name"]}: item {c["at"]} is held by a {c["how"]} with no seq or time')
        if c['holder_time'] < r['cut_time']:   # drawn before its session: the holder seq says nothing, it runs against time
            held.append(dict(rec=r['name'], source='check', rule='held before its session', column='held-before-session', digest=c['digest'],
                             seq=c['seq'], after=True, time=c['time'], head=f'{c["kind"]} held at seq {c["seq"]}', at=c['at'],
                             kind=c['kind'], how=c['how'], fold=c.get('fold', False), holder_time=c['holder_time']))
    r['matched_before_cut'] = {n: _matched(r['line'], n)[0] for n in counts()}
    r['held_before'] = len(held)
    if not held:
        return
    r['listing'] = (r.get('listing') or []) + held
    line = r['line'] + f' held-before-session {len(held)}'
    took = collections.Counter()
    for x in held:
        if x['how'] == 'turn' and (name := count_of(x['kind'])):
            took[name] += 1
    for name, n in took.items():
        got, total, m = _matched(line, name)
        if m is None:
            raise CutError(f'{r["name"]}: no {name} count on the check line to take {n} credits from')
        line = line[:m.start()] + f'{name} {got - n}/{total}' + line[m.end():]
    r['line'] = line


def unchecked_before_session(r):
    """Credited items held before the cut whose kind the coverage dump does not carry (cause group
    unchecked-kind-before-session). Notices share the tools count with calls and can be held by a turn or a gap: the
    upper bound is every notice outside the dump (tools total minus dump calls and notices, 0 once the dump carries
    notices) minus the notices with a missing or after-recording fate
    line. The kind of a fate line is the format word the check writes from the item kind (`missing: notice ...`,
    check_missing describe), never item text. Thinking and results are in no matched count, a hold credits nothing: n/a."""
    if r.get('rows_before_cut') is None:
        raise CutError(f'{r["name"]}: a cut recording without its rows before the cut, the unchecked kinds cannot be bounded')
    notices = _matched(r['line'], 'tools')[1] - sum(1 for c in r['coverage'] if c['kind'] in ('call', 'notice'))   # a dumped notice is checked by uncredit
    fated = sum(1 for x in r.get('listing') or [] if x['source'] == 'check' and x['rule'] in ('missing', 'missing-left-out/after-recording')
                and re.sub(r'^missing: ', '', x['head']).startswith('notice '))
    r['unchecked'] = {'thinking': None, 'notice': max(0, notices - fated), 'result': None}


def _less_all(line, moved):
    for column, n in moved.items():
        line = _less(line, column, n)
    return line

class GaugeStop(RuntimeError):
    """A drop line without `held` (PLAN 0b-1 3.3): the gauge stops, recount.py does not catch it."""


# the kinds of an AGR_UNSHOWN_DROPS line, each with its branch in ledger_rows
DROP_KINDS = ('drop', 'fate', 'scrollback-redraw')


def drop_lines(path):
    """The drop lines of an AGR_UNSHOWN_DROPS file, each with its `held` list."""
    with open(path, errors='replace') as fh:
        for line in fh:
            if line.strip():
                d = json.loads(line)
                if d.get('kind') not in DROP_KINDS:
                    raise GaugeStop('%s: a drops line of kind %r, the gate has no rule for it' % (path, d.get('kind')))
                if d['kind'] == 'drop' and 'held' not in d:
                    raise GaugeStop('%s: a drop line without held, the binary is older than PLAN 0b-1' % path)
                yield d


def read_whole(path):
    """(rule, text, holder seq, ms, rows as drawn) of every drop the binary held whole, for the gauge to test."""
    return [(d['rule'], d['text'], d['owner_seq'][i], ms, d['raw'][i]) for d in drop_lines(path) if d['kind'] == 'drop'
            for i, ms in enumerate(d['drops_at']) if d['held'][i] == 'whole']


def read_drops(path):
    """(rule, text) -> drop times in ms, from the AGR_UNSHOWN_DROPS file of the binary."""
    return {(d['rule'], d['text']): d['drops_at'] for d in drop_lines(path) if d['kind'] == 'drop'}


def ledger_rows(rec, drops_path, entries):
    """Rows of the ledger buckets from the AGR_UNSHOWN_DROPS file: `rows-not-kept/<rule>` one row per
    drop (weight `rows`), `shown-nowhere/<rule>` the same for a text no block holds, counted on its
    first drop only (the check counts distinct texts), `replaced-fate/<fate>` one row per replaced block,
    `scrollback-redraw` one row per dropped copy with its holder."""
    rows = []
    def base(rule, text, ms, **more):
        seqs = place(entries, ms)
        return dict(source='ledger', rule=rule, digest=digest(text), head=' '.join(text.split())[:60],
                    seq=seqs[0] if len(seqs) == 1 else None, seqs=seqs, tie=len(seqs) > 1, after=True, time=ms / 1000, **more)
    for d in drop_lines(drops_path):
        if d['kind'] == 'drop':
            for i, ms in enumerate(d['drops_at']):
                rows.append(dict(base(d['rule'], d['text'], ms, rows=d['rows'], counted=True), column='rows-not-kept/' + d['rule']))
                if d['held'][i] != 'whole':   # held by the entry of its own block only (0b-1): one counted row per run
                    rows.append(dict(base(d['rule'], d['text'], ms, rows=d['rows'], counted=d['first'][i], holder=d['owner_seq'][i], held=d['held'][i]),
                                     column='shown-nowhere/' + d['rule']))
        elif d['kind'] == 'fate':
            rows.append(dict(base(d['fate'], d['text'], d['time'], rows=1, counted=True), column='replaced-fate/' + d['fate']))
        elif d['kind'] == 'scrollback-redraw':   # one row per copy, tied to the check line's scrollback-redraw column
            rows.append(dict(base('scrollback-redraw', d['text'], d['time'], rows=1, counted=True, holder=d['holder_seq'],
                                  record_seq=d['seq']), column='scrollback-redraw'))
    return [dict(r, rec=rec) for r in rows]


def redraw_key(x):
    """(seq, holder seq) of a `listed: scrollback-redraw:` row."""
    return (x['seq'], x.get('holder'))


def lossy_expected(lossy, line=''):
    """Rows per column the ledger lines of the check output call for, and the scroll-back redraws the check line
    counts."""
    want = {}
    if m := re.search(r'(?<![\w-])scrollback-redraw (\d+)', line):
        want['scrollback-redraw'] = int(m[1])
    for l in lossy:
        if l.startswith('rows not kept:'):
            for m in re.finditer(r'([a-z-]+) (\d+) \(shown nowhere (\d+)\)', l):
                want['rows-not-kept/' + m[1]] = int(m[2])
                want['shown-nowhere/' + m[1]] = int(m[3])
        elif l.startswith('replaced rows by fate:'):
            for m in re.finditer(r'([a-z:-]+) (\d+)', l[len('replaced rows by fate:'):]):
                want['replaced-fate/' + m[1]] = int(m[2])
    return {k: v for k, v in want.items() if v}


def check_rows(rec, lines):
    """Rows of one recording's stderr lines: every problem line and every `listed:` line."""
    rows = []
    for line in lines:
        if is_listing_line(line):
            bucket, _, rest = line[len('listed: '):].partition(': ')
            rest, fields = split_fields(rest)
            body, after, seq, time = position(rest)
            rows.append(row(rec, 'check', bucket, bucket, body, after, seq, time))
            if bucket == 'scrollback-redraw':   # its holder, read before the head is cut to 60 characters
                m = re.search(r' holder seq (\d+)$', body.rstrip())
                rows[-1]['holder'] = int(m[1]) if m else None
            if fields:
                rows[-1]['fields'] = fields
            continue
        rule, column = rule_of(line)
        if column:
            body, after, seq, time = position(line)
            rows.append(row(rec, 'check', rule, column, body, after, seq, time))
    return rows


def expected(line, lossy):
    """The counts the rows must reach: the check line numbers and `missing left out` per reason."""
    num = lambda name: int(m[1]) if (m := re.search(r'(?<![\w-])' + re.escape(name) + r' (\d+)', line)) else 0
    want = {c: num(c) for c in COLUMNS if '/' not in c}
    for l in lossy:
        if l.startswith('missing left out:'):
            for m in re.finditer(r'([a-z-]+) (\d+)', l[len('missing left out:'):]):
                want['missing-left-out/' + m[1]] = int(m[2])
    return want


def void_results(results, expect=None, skip=()):
    """A recount that compared too little: a message, else None. expect is the number of recordings that must give a
    check line (at least one when None). skip names the known skips (name parts): a recording without a check line
    that is not named, or a named one that gave a check line, is VOID, so a returning recording and a new failure
    cannot balance out."""
    has = lambda r: r.get('line', '').startswith('check:')
    named = lambda r: any(k and k in r.get('name', '') for k in skip)
    problems = []
    got = sum(1 for r in results if has(r))
    if got < (expect if expect is not None else 1):
        problems.append(f'{got} recordings produced a check line, {expect if expect is not None else 1} expected')
    unnamed = [r.get('name', '?') for r in results if not has(r) and not named(r)]
    if unnamed and (expect is not None or skip):
        problems.append(f'no check line and not a named skip: {unnamed}')
    gave = [r.get('name', '?') for r in results if has(r) and named(r)]
    if gave:
        problems.append(f'named skip that gave a check line: {gave}')
    return 'GATE VOID: ' + '; '.join(problems) + ', too little was compared' if problems else None


def void_diff(old, new):
    """A diff with an empty listing on either side compared nothing: a message, else None."""
    if not old or not new:
        return f'DIFF VOID: an empty listing (old {len(old)} rows, new {len(new)} rows), nothing was compared'
    return None


def cut_proof_problems(r):
    """The cut of a recording rechecked from the rule: its proof row must be the anchor row and sit at the cut seq, the
    cut time must be the earlier of the anchor-mapped and the header place, with a positive span."""
    b = boundary_of(r['name'])
    if b is None:
        return []
    p = r.get('cut_proof') or {}
    if (p.get('role'), p.get('digest')) != (b['role'], b['digest']) or None in (p.get('time'), p.get('span'), p.get('header')) \
            or not p['span'] > 0 or p.get('seq') != r.get('cut_seq') or r.get('cut_time') != min(p['time'] - p['span'], p['header']):
        return [f'{r["name"]}: cut seq {r.get("cut_seq")} is not the boundary row {b} (proof {p})']
    return []


def verify(results):
    """Problems of the listing: a recording and column whose rows differ from the check line.
    Recordings without a check line (skipped, timeout) have no rows to compare."""
    bad = []
    for r in results:
        if not r['line'].startswith('check:'):
            continue
        have = collections.Counter(x['column'] for x in r.get('listing') or [] if x['source'] == 'check')
        cut = have.pop('no-transcript', 0)
        refused = {c[len('refused-'):]: have.pop(c) for c in list(have) if c.startswith('refused-')}
        if 'refused' in r:   # P1d part 2: a run that went through recount carries its refused line, one listed row per item and part
            if r['refused'] is None:
                bad.append(f'{r["name"]}: no single refused line after the check line')
            else:
                for part in sorted(set(refused) | set(r['refused'])):
                    if refused.get(part, 0) != r['refused'].get(part, 0):
                        bad.append(f'{r["name"]}: refused-{part} listed {refused.get(part, 0)}, refused line {r["refused"].get(part, 0)}')
        elif refused:
            bad.append(f'{r["name"]}: {sum(refused.values())} refused rows without a refused line')
        moved = {k: have.pop(c, 0) for k, c in (('pairings', 'moved-pairing'), ('fates', 'changed-fate'), ('items', 'changed-item'))}
        if r.get('moved') is None:
            if any(moved.values()):
                bad.append(f'{r["name"]}: {sum(moved.values())} moved-pairing, changed-fate or changed-item rows without a moved pairings line')
        else:
            for k, n in moved.items():
                if n != r['moved'][k]:
                    bad.append(f'{r["name"]}: {k} listed {n}, moved pairings line {r["moved"][k]}')
        bad += cut_proof_problems(r)
        if 'matched_before_cut' in r:   # P1c: the matched counts fell by the turn-held items moved to missing, per kind
            took = collections.Counter(count_of(x['kind']) for x in r.get('listing') or [] if x.get('rule') == 'held before its session' and x.get('how') == 'turn')
            for name in counts():
                if _matched(r['line'], name)[0] != r['matched_before_cut'][name] - took[name]:
                    bad.append(f'{r["name"]}: {name} matched {_matched(r["line"], name)[0]}, before the cut {r["matched_before_cut"][name]}, held before its session {took[name]}')
        if cut != r.get('cut', 0):
            bad.append(f'{r["name"]}: no-transcript listed {cut}, cut {r.get("cut", 0)}')
        want = expected(r['line'], r['lossy'])
        for column in sorted(set(have) | set(want)):
            if have[column] != want.get(column, 0):
                bad.append(f'{r["name"]}: {column} listed {have[column]}, check line {want.get(column, 0)}')
        if r.get('silent') is not None:
            weight = collections.Counter()
            for x in r.get('listing') or []:
                if x['source'] == 'ledger' and x['counted']:
                    weight[x['column']] += x['rows']
            # a scroll-back redraw is listed twice, by the drops record and by the check's listed line: the two tie
            # by (seq, holder seq) or the gate stops, so none of them is seen on one side only. A drops record is never
            # cut, so its line is found by the rule, also when the cut moved it to no-transcript.
            recs = collections.Counter((x['record_seq'], x['holder']) for x in r.get('listing') or []
                                       if x['source'] == 'ledger' and x['column'] == 'scrollback-redraw')
            said_rows = [x for x in r.get('listing') or [] if x['source'] == 'check' and x.get('rule') == 'scrollback-redraw']
            said = collections.Counter(map(redraw_key, said_rows))
            if recs != said:
                bad.append(f'{r["name"]}: scrollback-redraw drops records (seq, holder) {sorted(recs.elements())} and listed lines {sorted(said.elements())} differ')
            want = lossy_expected(r['lossy'], r['line'])
            if moved := sum(x['column'] == 'no-transcript' for x in said_rows):
                want['scrollback-redraw'] = want.get('scrollback-redraw', 0) + moved
            for column in sorted(set(weight) | set(want)):
                if weight[column] != want.get(column, 0):
                    bad.append(f'{r["name"]}: ledger {column} listed {weight[column]}, check output {want.get(column, 0)}')
            got = collections.Counter(x['column'] for x in r.get('listing') or [] if x['source'] == 'gauge' and x['counted'])
            if got.pop('no-transcript', 0):
                bad.append(f'{r["name"]}: gauge rows in no-transcript, gauge rows are never cut')
            for column in sorted(set(got) | set(r['silent'])):
                if got[column] != r['silent'].get(column, 0):
                    bad.append(f'{r["name"]}: gauge {column} listed {got[column]}, gauge count {r["silent"].get(column, 0)}')
    return bad


def key(x):
    """The gate key of a row, the position (seq, ties) is not part of it. The block id is part of it where the row has one."""
    ms = None if x.get('time') is None else round(x['time'] * 1000)
    return (x.get('rec'), x['source'], x['rule'], x['column'], x['digest'], ms, x.get('block'))


def diff(old, new):
    """(risen, fallen): rows whose key count went up, rows whose key count went down. Same text at
    two times is two keys, the same text twice at one time is one key with count 2."""
    a, b = collections.Counter(map(key, old)), collections.Counter(map(key, new))
    heads = {key(x): x for x in old + new}
    out = lambda delta: [(k, n, heads[k]) for k, n in sorted(delta.items(), key=lambda kv: tuple(map(str, kv[0])))]
    return out(b - a), out(a - b)


def diff_lines(old, new):
    """The printable lines of a diff: (lines, risen total, fallen total). One line per ROW of a key that rose (the rows of the
    new side) or fell (the rows of the old side), each with its own seq, never two rows of one side as one line. A key with a
    count above 1 or more rows than its delta is tagged `xN of M` and lists every row, so the reader sees which seq it is."""
    risen, fallen = diff(old, new)
    by_old, by_new = collections.defaultdict(list), collections.defaultdict(list)
    for x in old:
        by_old[key(x)].append(x)
    for x in new:
        by_new[key(x)].append(x)
    num = lambda x: tuple(x['seqs']) if isinstance(x.get('seqs'), list) else (x.get('seq') if x.get('seq') is not None else -1,)   # seq as a number, never as text
    lines = []
    for tag, delta, side, other in (('RISEN', risen, by_new, by_old), ('FALLEN', fallen, by_old, by_new)):
        for k, n, _ in delta:
            rows = sorted(side[k], key=num)
            # a key that exists on both sides (a partial rise or fall) also names the seqs of the other side, so the reader sees which row is new
            also = 'other side seq ' + str([x.get('seqs') or x.get('seq') for x in sorted(other[k], key=num)]) if other.get(k) else ''
            for x in rows:
                lines.append(' '.join(str(p) for p in (tag, f'x{n}' if len(rows) == 1 else f'x{n} of {len(rows)}', k[0], x['source'], x['column'],
                                                        x['digest'], 'time', x.get('time'), 'seq', x.get('seqs') or x.get('seq'),
                                                        'block ' + str(x['block']) if x.get('block') is not None else '', also,
                                                        'tie' if x.get('tie') else '', x.get('head')) if p != ''))
    return lines, sum(n for _, n, _ in risen), sum(n for _, n, _ in fallen)


def ties(results):
    """Per recording: (rows, rows with a tie set), for the summary on stderr."""
    return {r['name']: (len(r.get('listing') or []), sum(bool(x.get('tie')) for x in r.get('listing') or []))
            for r in results}


def read(path):
    with open(path, errors='replace') as fh:
        return [json.loads(l) for l in fh if l.strip()]


def write(results, path):
    with open(path, 'w') as fh:
        for r in results:
            for x in r.get('listing') or []:
                fh.write(json.dumps(x, sort_keys=True) + '\n')


def self_test():
    lines = [
        'no match: Assistant some text [seq 7, time 4.200]',
        'duplicate of a gap: User hi [seq 9, time 2.000]',
        'missing: call Bash(ls) [after seq none, time -3.500]',
        'missing left out: after-recording 1, never-drawn 2',
        'missing: prompt hi (1 of 2 with this head) [after seq 4, time 8.000]',
        'ambiguous flag, an old and a new window fit (missing flag): Tool x [seq 1, time 0.100]',
        'end of run, /resume was not followed by a turn: [seq 5, time 2.000]',
        'listed: unverified: Tool Bash(x) [seq 3, time 1.000]',
        'listed: missing-left-out/after-recording: prompt later [after seq 2, time 700.000]',
        'listed: scrollback-redraw: Bash(x) ⎿ ok holder seq 1 [seq 4, time 2.500]',
    ]
    rows = check_rows('rec', lines)
    assert [r['column'] for r in rows] == ['wrong', 'duplicates', 'missing', 'missing', 'missing-flags', 'wrong',
                                           'unverified', 'missing-left-out/after-recording', 'scrollback-redraw'], rows
    assert (rows[-1]['seq'], rows[-1]['time']) == (4, 2.5), rows[-1]
    assert rows[2]['seq'] is None and rows[2]['after'] and rows[2]['time'] == -3.5
    assert rows[0]['seq'] == 7 and not rows[0]['after']
    line = 'check: prompts 1/1 wrong 2 duplicates 1 stale-running 0 wrong-flags 0 missing-flags 1 missing 2 unverified 1 earlier-version-gaps 0 scrollback-redraw 1'
    res = [dict(name='rec', line=line, lossy=['missing left out: after-recording 1'], listing=rows)]
    assert verify(res) == [], verify(res)
    res[0]['listing'] = rows[1:]
    assert verify(res) == ['rec: wrong listed 1, check line 2'], verify(res)
    res[0]['listing'] = rows + [rows[0]]
    assert verify(res) == ['rec: wrong listed 3, check line 2'], verify(res)
    # a same text at two positions is two rows, a text digest does not merge them
    a, b = check_rows('r', ['no match: User same [seq 1, time 1.000]', 'no match: User same [seq 8, time 9.000]'])
    assert a['digest'] == b['digest'] and (a['seq'], b['seq']) == (1, 8)
    # a gap inserted before the drop point does not move the mapping, it goes by time
    tl = [(1000, 0), (2000, 1), (2000, 2), (5000, 3)]
    assert place(tl, 500) == [] and place(tl, 1500) == [0] and place(tl, 4000) == [1, 2] and place(tl, 5500) == [3]
    import tempfile, os
    with tempfile.TemporaryDirectory() as d:
        f = os.path.join(d, 'drops.jsonl')
        open(f, 'w').write('\n'.join(json.dumps(x) for x in [
            dict(kind='drop', rule='strip-held', text='a b', rows=2, drops_at=[1500, 4000], unshown=True,
                 held=['none', 'none'], first=[True, False], owner_seq=[None, None], raw=['a\nb', 'a\nb']),
            dict(kind='drop', rule='strip-held', text='held', rows=1, drops_at=[1500], unshown=False,
                 held=['whole'], first=[False], owner_seq=[0], raw=['held']),
            dict(kind='drop', rule='replaced-animation', text='own', rows=1, drops_at=[1500, 4000, 4000], unshown=True,
                 held=['whole', 'none', 'none'], first=[False, True, False], owner_seq=[1, None, None], raw=['own', 'own', ' own']),
            dict(kind='fate', fate='superseded', text='x', time=1000),
            dict(kind='scrollback-redraw', text='y z', time=2500, seq=2, holder_seq=0)]))
        lr = ledger_rows('rec', f, tl)
        # a scroll-back redraw is a ledger row of its own bucket, tied to the check line's column, and the check
        # lists it once more by its listed line
        sb = check_rows('rec', ['listed: scrollback-redraw: y z holder seq 0 [seq 2, time 2.500]'])
        long = check_rows('rec', ['listed: scrollback-redraw: ' + 'w ' * 40 + 'holder seq 12 [seq 2, time 2.500]'])
        assert redraw_key(long[0]) == (2, 12), long   # the holder survives the 60-character head
        res = [dict(name='rec', line='check: wrong 0 scrollback-redraw 1', lossy=['rows not kept: strip-held 5 (shown nowhere 2), replaced-animation 3 (shown nowhere 1)', 'replaced rows by fate: superseded 1'], silent={}, listing=lr + sb)]
        assert verify(res) == [], verify(res)
        res[0]['listing'] = [x for x in lr if x['column'] != 'scrollback-redraw'] + sb
        assert 'rec: ledger scrollback-redraw listed 0, check output 1' in verify(res), verify(res)
        # each drops record ties to one listed line by its seq and holder seq
        off = check_rows('rec', ['listed: scrollback-redraw: y z holder seq 1 [seq 2, time 2.500]'])
        res[0]['listing'] = lr + off
        assert verify(res) == ['rec: scrollback-redraw drops records (seq, holder) [(2, 0)] and listed lines [(2, 1)] differ'], verify(res)
        res[0]['listing'] = [x for x in lr if not (x['column'].startswith('shown-nowhere') and not x['counted'])] + [x for x in lr if x['column'].startswith('shown-nowhere') and not x['counted']] + sb
        assert verify(res) == []
        res[0]['listing'] = lr[1:]
        assert verify(res), 'a missing ledger row must fail'
        # the whole drops the gauge tests against their holder entry (PLAN 0b-1 3.4)
        assert read_whole(f) == [('strip-held', 'held', 0, 1500, 'held'), ('replaced-animation', 'own', 1, 1500, 'own')], read_whole(f)
        # a drops line of a kind the gate has no rule for stops it
        open(f, 'w').write(json.dumps(dict(kind='other', text='a', time=1500)))
        try:
            ledger_rows('rec', f, tl)
            raise AssertionError('a drops line of an unknown kind must stop the gate')
        except GaugeStop:
            pass
        # a drop line without `held` stops the gauge (PLAN 0b-1 3.3), there is no path for an older binary
        open(f, 'w').write(json.dumps(dict(kind='drop', rule='strip-held', text='a', rows=1, drops_at=[1500], unshown=True)))
        for reader in (lambda: ledger_rows('rec', f, tl), lambda: read_whole(f)):
            try:
                reader()
                raise AssertionError('a drop line without held must stop the gauge')
            except GaugeStop:
                pass
    # the gate diff (attacks of review-gate-tool as tests)
    mk = lambda text, ms, seq=0, **more: dict(rec='r', source='gauge', rule='strip-held', column='strip-held/other',
                                               digest=digest(text), time=ms / 1000, seq=seq, tie=False, head=text, **more)
    two = [mk('a', 1000), mk('a', 1000)]
    assert diff(two, two) == ([], [])
    risen, fallen = diff(two, [mk('a', 1000), mk('a', 5000)])              # one copy moves to another page time
    assert [(k[5], n) for k, n, _ in risen] == [(5000, 1)] and [(k[5], n) for k, n, _ in fallen] == [(1000, 1)]
    risen, fallen = diff([mk('a', 1000), mk('b', 5000)], [mk('b', 1000), mk('a', 5000)])   # two texts swap times
    assert len(risen) == 2 and len(fallen) == 2
    risen, fallen = diff([mk('a', 1000, seq=3)], [mk('a', 1000, seq=4)])   # a gap inserted earlier shifts every seq
    assert (risen, fallen) == ([], [])
    risen, fallen = diff([mk('a', 1000), mk('b', 1000)], [mk('b', 1000), mk('a', 1000)])   # moved inside one page time
    assert (risen, fallen) == ([], [])                                     # the documented limit, not seen
    risen, fallen = diff([mk('a', 1000)], [])                               # a text gone is a fallen row
    assert risen == [] and len(fallen) == 1
    risen, fallen = diff([mk('a', 1000)], [mk('b', 1000)])                  # one text rises while another falls
    assert len(risen) == 1 and len(fallen) == 1
    # Q17: a recording counts only from the cut, its early rows are listed, never counted.
    # The cut is derived per conversion from the boundary row, the same row sits at another seq on another binary.
    T = 423680.68
    TEXT = 'anchor text of the test'                                  # the script holds only a digest of the real anchor, never its text
    BOUNDARY['0to19ot'] = dict(role='user', digest=digest(TEXT), session='c0ed4aed')
    H = 423318.433                                                    # the transcript's earliest stamp by the cast-header clock
    boundary = lambda seq, **more: dict(dict(cut_seq=seq, cut_time=H, coverage=[], rows_before_cut={}, cut_proof=dict(seq=seq, time=T, span=span, header=H, role='user', digest=digest(TEXT))), **more)
    turns = lambda at, t=T: [dict(seq=i, time=1.0 + i, role='assistant', text='x') for i in range(at)] + [dict(seq=at, time=t, role='user', text=TEXT)]
    # the frozen transcript of the session: its first typed prompt is the anchor, its earliest stamp is where the session starts.
    # The file is not in time order, some lines carry no stamp, a compact summary and a meta line are no typed prompt.
    S = 'c0ed4aed-0000'
    line = lambda stamp, text=None, **more: json.dumps(dict(dict(type='user' if text is not None else 'assistant', sessionId=S,
                                                                 message=dict(content=text if text is not None else [dict(type='text')])),
                                                            **({'timestamp': stamp} if stamp else {}), **more))
    lines = [line(None), line('2026-11-10T12:08:00.243Z', 'summary of the earlier session', isCompactSummary=True),
             line('2026-11-10T12:07:00.332Z'), line('2026-11-10T12:06:59.433Z'),
             line('2026-11-10T12:08:30.000Z', 'a meta line', isMeta=True),
             line('2026-11-10T12:12:40.556Z', TEXT), line('2026-11-10T12:13:25.000Z', 'a later prompt')]
    tr = parse_transcript(lines)
    hist = [(digest('typed elsewhere'), 'aaaa1111-x'), (digest(TEXT), '2cb36e58-0000'), (digest('later'), '2cb36e58-0000')]   # a continued session keeps logging under the old id
    span = 341.123                                                                                       # anchor stamp minus the earliest stamp
    # The cut is the EARLIER of two places of the earliest stamp: mapped back from the anchor row, and by the cast-header clock
    # (cast start + cast time). Either can lie late (the anchor row drawn after it was typed, the header clock clamped), the earlier never takes more.
    C0 = tr[1] - H                                                    # a cast header start that puts the earliest stamp at H
    cut = lambda at, t=T, c0=C0: derive_cut('rec_0to19ot.cast', turns(at, t), hist, tr, c0)
    for at in (6976, 7059, 4599):                                   # another binary, the anchor row at another seq
        seq, cut_time, anchor, header = cut(at)
        assert (seq, anchor, cut_time) == (at, T, H) and abs(header - H) < 1e-6, (seq, cut_time, anchor, header)   # the header place is earlier
    seq, cut_time, anchor, header = cut(50, 423658.078)             # another converter, an earlier anchor row: the anchor place is earlier
    assert anchor == 423658.078 and abs(cut_time - (423658.078 - span)) < 1e-6
    seq, cut_time, anchor, header = cut(50, T, tr[1] - 423400.0)    # a later header place: the anchor place is the cut
    assert abs(cut_time - (T - span)) < 1e-6 and abs(header - 423400.0) < 1e-6
    # the same text as a gap row is no second anchor, only user rows count
    assert derive_cut('rec_0to19ot.cast', turns(60) + [dict(seq=70, time=T + 900, role='gap', text=TEXT)], hist, tr, C0)[0] == 60
    # a compact summary with the same text is no typed prompt and no repeat
    assert derive_cut('rec_0to19ot.cast', turns(60), hist, parse_transcript(lines + [line('2026-11-10T12:20:00.000Z', TEXT, isCompactSummary=True)]), C0)[0] == 60
    other = lambda **more: line('2026-11-10T12:30:00.000Z', TEXT, **more)
    for bad_turns, bad_hist, bad_tr, bad_cast in (
            (turns(60) + [dict(seq=80, time=T + 900, role='user', text=TEXT)], hist, tr, C0),   # the text twice in the output
            ([dict(seq=1, time=T, role='user', text='other')], hist, tr, C0),                 # not in the output
            (turns(5), hist + [(digest(TEXT), 'aaaa1111-x')], tr, C0),                        # twice in the prompt log
            (turns(5), [], tr, C0),                                                           # not in the prompt log
            (turns(5), hist, parse_transcript(lines + [other()]), C0),                        # typed twice in the transcript
            (turns(5), hist, parse_transcript([l.replace(S, 'bbbb2222-x') for l in lines]), C0),   # the transcript of another session
            (turns(5), hist, parse_transcript(lines + [line('2026-11-10T12:10:00.000Z', 'an earlier prompt')]), C0),   # not the first typed prompt
            (turns(5), hist, parse_transcript([l for l in lines if TEXT not in l]), C0),      # not in the transcript
            (turns(5), hist, None, C0),                                                   # no transcript
            (turns(5), hist, tr, None)):                                                    # no cast header start
        try:
            derive_cut('rec_0to19ot.cast', bad_turns, bad_hist, bad_tr, bad_cast)
        except CutError:
            pass
        else:
            raise AssertionError('an anchor that is not proven by the transcript, the log and the output must fail loud')
    # the log and the transcript are read from their frozen copies only: another content fails loud
    import os, tempfile
    with tempfile.TemporaryDirectory() as d:
        hp, tp = os.path.join(d, 'h.jsonl'), os.path.join(d, 't.jsonl')
        with open(hp, 'w') as fh:
            fh.write(json.dumps(dict(display=TEXT, sessionId='2cb36e58-0000', timestamp=1)) + '\n')
        with open(tp, 'w') as fh:
            fh.write('\n'.join(lines) + '\n')
        sha = lambda p: hashlib.sha256(open(p, 'rb').read()).hexdigest()
        assert read_history(hp, sha(hp)) == [(digest(TEXT), '2cb36e58-0000')]
        assert read_transcript(tp, sha(tp)) == tr
        for reader, path in ((read_history, hp), (read_transcript, tp)):
            try:
                reader(path, '0' * 64)
            except CutError:
                pass
            else:
                raise AssertionError('a copy that is not the frozen one must fail loud')
    # P1d: the check's start of the cut session against the cut. Equal or later passes with the difference, earlier,
    # missing or doubled fails loud, else an older binary or a renamed line turns the compare off. Other sessions and the
    # count of items without a session id are not compared.
    own = 'session start c0ed4aed 423318.433'
    rest = ['session start aaaa1111 -5.000', 'items without a session id: 3']
    assert session_start('rec_0to19ot.cast', [own] + rest, 423318.433) == (423318.433, 0.0)
    assert session_start('rec_0to19ot.cast', rest + ['session start c0ed4aed 423319.911'], 423318.433) == (423319.911, 1.478)
    for bad in (['session start c0ed4aed 423318.432'] + rest, rest, [own, own], [own, 'session start c0ed4aed 423320.000'], []):
        try:
            session_start('rec_0to19ot.cast', bad, 423318.433)
        except CutError:
            pass
        else:
            raise AssertionError(f'the start of the cut session must be there once and not before the cut: {bad}')
    assert all(map(is_session_line, [own] + rest))
    assert not is_session_line('no match: User session start c0ed4aed 1.000 [seq 3, time 1.000]')
    assert derive_cut('x_0tabc.cast', []) is None
    lines = ['no match: Assistant early [seq 100, time 4.200]',
             'no match: Assistant late [seq 5000, time 50.000]',
             'no match: Assistant early seq, late time [seq 200, time 431200.000]',
             'missing: call Bash(ls) [after seq 100, time 60.000]']
    rows = check_rows('rec_0to19ot.cast', lines)
    res = [dict(name='rec_0to19ot.cast', line='check: wrong 3 duplicates 0 stale-running 0 wrong-flags 0 missing-flags 0 missing 1 unverified 0 earlier-version-gaps 0',
                lossy=[], listing=rows, **boundary(4079))]
    apply_cut(res)
    assert res[0]['cut'] == 1, res[0]['cut']                       # own seq below the cut and a known time below the boundary time
    # a check row with its own seq below the cut but its time between the cast-header start and the mapped cut fails loud, in either order
    lines3 = ['no match: Assistant between [seq 100, time 423325.000]']
    for h, t in ((H, T), (T - span + 10.0, 423325.0 - 5.0 + span)):   # the header place first, then the anchor place first
        r3 = [dict(name='rec_0to19ot.cast', line='check: wrong 1', lossy=[], listing=check_rows('rec_0to19ot.cast', lines3),
                   cut_seq=4079, cut_time=min(h, t - span), cut_proof=dict(seq=4079, time=t, span=span, header=h, role='user', digest=digest(TEXT)))]
        try:
            apply_cut(r3)
        except CutError:
            pass
        else:
            raise AssertionError('a check row inside the header-to-cut window must fail loud')
    # a scroll-back redraw row inside the window asks nothing of the transcript (its holder is in the output): it is
    # left out of the window test, and is counted per recording. before_cut still decides its column: a window row lies at
    # or after the cut time, so it stays a scrollback-redraw row. Any other kind there still fails.
    redraw_in = ['listed: scrollback-redraw: Bash(x) holder seq 90 [seq 100, time 423325.000]']
    r4w = [dict(name='rec_0to19ot.cast', line='check: wrong 0 scrollback-redraw 1', lossy=[], problems=[],
                listing=check_rows('rec_0to19ot.cast', redraw_in), **boundary(4079))]
    apply_cut(r4w)
    assert r4w[0]['window_redraw'] == 1 and r4w[0]['cut'] == 0, r4w[0]
    assert [x['column'] for x in r4w[0]['listing']] == ['scrollback-redraw'] and ' scrollback-redraw 1' in r4w[0]['line'], r4w[0]
    assert verify(r4w) == [], verify(r4w)
    assert res[0]['window_redraw'] == 0, res[0]
    # a redraw before the cut: its listed line moves to no-transcript and the check line falls, its drops record is never
    # cut. The tie and the ledger count go by the rule, so the record still finds its line.
    import tempfile, os
    with tempfile.TemporaryDirectory() as d:
        f = os.path.join(d, 'drops.jsonl')
        open(f, 'w').write(json.dumps(dict(kind='scrollback-redraw', text='y z', time=2500, seq=2, holder_seq=0)) + '\n')
        cut_lr = ledger_rows('rec_0to19ot.cast', f, [(2500, 2)])
    before = check_rows('rec_0to19ot.cast', ['listed: scrollback-redraw: y z holder seq 0 [seq 2, time 2.500]'])
    rb = [dict(name='rec_0to19ot.cast', line='check: wrong 0 scrollback-redraw 1', lossy=[], problems=[], silent={},
               listing=cut_lr + before, **boundary(4079))]
    apply_cut(rb)
    assert rb[0]['cut'] == 1 and ' scrollback-redraw 0' in rb[0]['line'], rb[0]
    assert verify(rb) == [], verify(rb)
    rb[0]['listing'] = cut_lr + [dict(before[0], holder=1)]
    assert any('drops records (seq, holder) [(2, 0)] and listed lines [(2, 1)] differ' in q for q in verify(rb)), verify(rb)
    mixed = redraw_in + ['listed: unverified: Tool Bash(y) [seq 101, time 423326.000]']
    try:
        apply_cut([dict(name='rec_0to19ot.cast', line='check: wrong 0 unverified 1 scrollback-redraw 1', lossy=[], problems=[],
                        listing=check_rows('rec_0to19ot.cast', mixed), **boundary(4079))])
    except CutError as e:
        assert ' 1 check rows ' in str(e), e
    else:
        raise AssertionError('another kind inside the window must still fail loud next to an exempt redraw row')
    assert [x['column'] for x in res[0]['listing']] == ['no-transcript', 'wrong', 'wrong', 'missing'], res[0]['listing']
    assert ' wrong 2 ' in res[0]['line'] and ' missing 1 ' in res[0]['line'], res[0]['line']
    assert verify(res) == [], verify(res)                           # counters and rows still reach each other
    # a cut recording without its derived cut fails loud
    try:
        apply_cut([dict(name='rec_0to19ot.cast', line='check: wrong 0', lossy=[], listing=[])])
    except CutError:
        pass
    else:
        raise AssertionError('no derived cut must fail loud')
    # a planted wrong cut (the proof row sits at another seq) must fail verify
    wrong = [dict(res[0], cut_seq=4079, cut_proof=dict(seq=3713, time=T, span=span, header=H, role='user', digest=digest(TEXT)))]
    assert any('cut' in q for q in verify(wrong)), verify(wrong)
    wrong = [dict(res[0], cut_proof=dict(seq=4079, time=T, span=0.0, header=H, role='user', digest=digest(TEXT)))]     # a zero span: not the mapped earliest stamp
    assert any('cut' in q for q in verify(wrong)), verify(wrong)
    wrong = [dict(res[0], cut_seq=4079, cut_time=T - span, cut_proof=dict(seq=4079, time=T, span=span, header=H, role='user', digest=digest(TEXT)))]   # the later of the two places
    assert any('cut' in q for q in verify(wrong)), verify(wrong)
    wrong = [dict(res[0], cut_seq=4079, cut_time=H + 1.0, cut_proof=dict(seq=4079, time=T, span=span, header=H, role='user', digest=digest(TEXT)))]   # the cut moved up
    assert any('cut' in q for q in verify(wrong)), verify(wrong)
    wrong = [dict(res[0], cut_proof=dict(seq=4079, time=T, role='user', digest=digest('other')))]
    assert any('cut' in q for q in verify(wrong)), verify(wrong)
    # a `listed:` row with its own seq below the cut moves too, and its counter falls with it
    lines2 = ['listed: unverified: Tool Bash(x) [seq 200, time 1.000]', 'listed: unverified: Tool Bash(y) [seq 8000, time 90.000]']
    res2 = [dict(name='rec_0to19ot.cast', line='check: wrong 0 unverified 2', lossy=[], listing=check_rows('rec_0to19ot.cast', lines2), **boundary(4079))]
    apply_cut(res2)
    assert res2[0]['cut'] == 1 and [x['column'] for x in res2[0]['listing']] == ['no-transcript', 'unverified'], res2[0]['listing']
    assert ' unverified 1' in res2[0]['line'] and verify(res2) == [], (res2[0]['line'], verify(res2))
    # a missing row is anchored, not own: it is never cut, it stays missing
    assert not before_cut(res2[0], dict(after=True, seq=100, time=1.0))
    # a gauge (loss) row is never cut, it stays in its loss column and its count (the cut counts against us, P1a)
    g = lambda col, seq, counted=True, **more: dict(dict(rec='rec_0to19ot.cast', source='gauge', rule='replaced-animation', column=col,
                                                         digest='0' * 16, time=1.0, seq=seq, after=True, tie=False, head='x', counted=counted), **more)
    res3 = [dict(name='rec_0to19ot.cast', line='check: wrong 0', lossy=[], problems=[],
                 silent={'replaced-animation/partly': 2, 'shown': 1},
                 listing=[g('replaced-animation/partly', 300), g('replaced-animation/partly', 9000), g('shown', 5000),
                          g('replaced-animation/partly', 10, counted=False)],
                 **boundary(4079))]
    apply_cut(res3)
    assert [x['column'] for x in res3[0]['listing']] == ['replaced-animation/partly'] * 2 + ['shown', 'replaced-animation/partly'], res3[0]['listing']
    assert res3[0]['silent'] == {'replaced-animation/partly': 2, 'shown': 1} and 'cut_gauge' not in res3[0], res3[0]
    assert verify(res3) == [], verify(res3)
    planted = [dict(res3[0], listing=res3[0]['listing'] + [g('no-transcript', 5)])]    # a gauge row in no-transcript is never valid
    assert verify(planted), 'a cut gauge row must fail verify'
    # P1c: an item of the cut session held by a row drawn before its session is no credit. It moves to missing as
    # `held before its session`: a turn-held item (folded calls too, each counts 1) leaves the matched count of its kind,
    # a gap-held one is in no matched count. Held before = holder time below the cut time, the holder seq says nothing
    # (seq runs against time in the turns file).
    cov = lambda at, kind, how, seq, time, holder_time, fold=False: dict(at=at, kind=kind, how=how, fold=fold, seq=seq, time=time,
                                                                         holder_time=holder_time, digest=digest(f'item {at}'))
    coverage = [cov(1, 'prompt', 'turn', 10, H + 70, 1.0),                 # moves: prompts -1
                cov(2, 'call', 'gap', 20, H + 71, 2.0),                    # moves: missing only
                cov(3, 'call', 'turn', 30, H + 72, 3.0, fold=True),        # moves: a folded call counts 1 in tools
                cov(4, 'answer', 'turn', 40, H + 73, 4.0),                 # a turn holding two items: both move
                cov(5, 'answer', 'turn', 40, H + 73, 4.0),
                cov(6, 'call', 'turn', 4100, H + 74, H - 1.0),             # seq at the cut, drawn before the cut time: moves
                cov(7, 'call', 'turn', 5000, H + 75, H + 75),              # held at and after the cut: credited
                cov(8, 'call', 'turn', 10, H - 50.0, 1.0),                 # an item before the cut time (an earlier session's history): credited
                cov(9, 'call', 'none', None, H + 76, None),                # held by nothing: untouched
                cov(10, 'call', 'turn', 10, H + 77, H + 5.0)]              # below the cut seq but drawn after the cut: credited, seq runs against time
    line4 = 'check: prompts 2/3 answers 2/2 tools 6/9 wrong 0 duplicates 0 stale-running 0 wrong-flags 0 missing-flags 0 missing 1 unverified 0 earlier-version-gaps 0'
    res4 = [dict(name='rec_0to19ot.cast', line=line4, lossy=[], problems=[],
                 listing=check_rows('rec_0to19ot.cast', ['missing: call Bash(ls) [after seq 100, time 60.000]']), **boundary(4079, coverage=coverage))]
    apply_cut(res4)
    held = [x for x in res4[0]['listing'] if x['rule'] == 'held before its session']
    assert sorted(x['at'] for x in held) == [1, 2, 3, 4, 5, 6] and all(x['column'] == 'held-before-session' for x in held), held
    # the credits leave into their own listed column, missing does not move (ruled: P1c v3)
    assert ' prompts 1/3 answers 0/2 tools 4/9 ' in res4[0]['line'] and ' missing 1 ' in res4[0]['line'], res4[0]['line']
    assert res4[0]['line'].endswith(' held-before-session 6'), res4[0]['line']
    assert res4[0]['held_before'] == 6 and verify(res4) == [], verify(res4)
    # kinds outside the dump held before the cut (cause group unchecked-kind-before-session): notices get an upper bound, all
    # notices (tools total minus dump calls) minus those with a missing or after-recording fate line, the kind read from the
    # format word the check writes (`missing: notice ...`), never from item text. A gap-held notice has no fate line, it counts.
    # Thinking and results are in no matched count, a hold credits nothing: n/a (None).
    res5 = [dict(res4[0], line=line4, listing=check_rows('rec_0to19ot.cast', ['missing: call Bash(ls) [after seq 100, time 60.000]']),
                 coverage=coverage, rows_before_cut={'thinking': 2, 'tool': 5})]
    apply_cut(res5)
    assert res5[0]['unchecked'] == {'thinking': None, 'notice': 2, 'result': None}, res5[0]['unchecked']   # tools total 9, 7 dump calls
    fated = ['missing: notice Usage limit reached [after seq 100, time 60.000]',
             'listed: missing-left-out/after-recording: notice Usage limit reached later [after seq none, time 90.000]',
             'listed: missing-left-out/never-drawn: notice another [after seq none, time 91.000]']   # never-drawn is no missing or after-recording line
    res6 = [dict(res4[0], line=line4.replace(' missing 1 ', ' missing 2 '), listing=check_rows('rec_0to19ot.cast', fated), coverage=coverage, rows_before_cut={})]
    apply_cut(res6)
    assert res6[0]['unchecked']['notice'] == 0, res6[0]['unchecked']    # both notices have a fate line, none can be held
    res7 = [dict(res6[0], line=line4.replace(' missing 1 ', ' missing 1 '), listing=check_rows('rec_0to19ot.cast', fated[:1]), coverage=coverage, rows_before_cut={})]
    apply_cut(res7)
    assert res7[0]['unchecked']['notice'] == 1, res7[0]['unchecked']    # the other notice has no fate line (held by a gap or a turn): it counts
    # the kind is the word right after the line prefix, never a word of the item text
    texty = ['missing: answer notice how the rows move [after seq 100, time 61.000]', 'missing: call Bash(echo notice ) [after seq 100, time 62.000]',
             'listed: missing-left-out/after-recording: prompt notice this [after seq none, time 92.000]']
    res8 = [dict(res6[0], listing=check_rows('rec_0to19ot.cast', texty), coverage=coverage, rows_before_cut={})]
    apply_cut(res8)
    assert res8[0]['unchecked']['notice'] == 2, res8[0]['unchecked']    # no notice fate line among them, both notices count
    try:
        apply_cut([dict(res5[0], line=line4, listing=[], rows_before_cut=None)])
    except CutError:
        pass
    else:
        raise AssertionError('a cut recording without its rows before the cut must fail loud')
    planted = [dict(res4[0], line=res4[0]['line'].replace(' tools 4/9 ', ' tools 5/9 '))]   # a matched count that does not fall with its rows
    assert any('held before' in q for q in verify(planted)), verify(planted)
    planted = [dict(res4[0], line=res4[0]['line'].replace(' held-before-session 6', ' held-before-session 5'))]
    assert verify(planted), verify(planted)
    try:
        apply_cut([dict(name='rec_0to19ot.cast', line=line4, lossy=[], problems=[], listing=[], **boundary(4079, coverage=None))])   # no dump: no proof the credits are of the session
    except CutError:
        pass
    else:
        raise AssertionError('a cut recording without its coverage dump must fail loud')
    # P1d part 2: every dumped kind has its count, a notice shares tools with calls, thinking is in no count. A kind
    # outside the table is a named error, never a bare KeyError.
    assert count_of('prompt') == 'prompts' and count_of('notice') == 'tools' and count_of('thinking') is None
    try:
        count_of('result')
    except UnknownKind as e:
        assert 'result' in str(e), e
    else:
        raise AssertionError('a kind without a count must fail loud')
    # one column: a notice and a thinking block held before the cut join held-before-session, the notice leaves tools,
    # thinking leaves no count
    cov9 = coverage + [cov(11, 'notice', 'turn', 50, H + 78, H - 2.0), cov(12, 'thinking', 'turn', 60, H + 79, H - 3.0)]
    res9 = [dict(res4[0], line=line4.replace(' tools 6/9 ', ' tools 6/8 '), listing=check_rows('rec_0to19ot.cast', ['missing: call Bash(ls) [after seq 100, time 60.000]']),
                 coverage=cov9, rows_before_cut={})]
    apply_cut(res9)
    held = [x for x in res9[0]['listing'] if x['rule'] == 'held before its session']
    assert sorted(x['at'] for x in held) == [1, 2, 3, 4, 5, 6, 11, 12] and all(x['column'] == 'held-before-session' for x in held), held
    assert ' prompts 1/3 answers 0/2 tools 3/8 ' in res9[0]['line'] and res9[0]['line'].endswith(' held-before-session 8'), res9[0]['line']
    assert verify(res9) == [], verify(res9)
    # the dump carries every notice (tools 8 = 7 calls and 1 notice): no kind with a count is left outside it, the bound reads 0
    assert res9[0]['unchecked']['notice'] == 0, res9[0]['unchecked']
    # the refused line: one per run, right after the check line, its counts by name, None when there is none
    assert parse_refused(['check: x', 'refused before-session 3']) == {'before-session': 3}
    assert parse_refused(['check: x', 'refused before-session 3 after-recording 2']) == {'before-session': 3, 'after-recording': 2}
    assert parse_refused(['check: x']) is None and parse_refused(['refused before-session 1', 'refused before-session 1']) is None
    for odd in ('refused before-session 1 outside-window 2', 'refused before-session 1 after-recording x'):
        try:
            parse_refused(['check: x', odd])
        except UnknownPart:
            continue
        raise AssertionError(f'a refused line with an unknown or unread part must fail: {odd}')
    # every refused item is a listed row, after its nearest held item: it is never cut
    rl = ['listed: refused-before-session: call Bash(make two) [not held] [after seq 1, time 9.000]',
          'listed: refused-before-session: prompt go on [held by seq 7] [after seq 2, time 10.000]']
    res10 = [dict(name='x_0tabc.cast', line='check: wrong 0 duplicates 0 missing 0', lossy=[], listing=check_rows('x_0tabc.cast', rl), refused={'before-session': 2})]
    assert [x['column'] for x in res10[0]['listing']] == ['refused-before-session'] * 2
    assert all(x['after'] for x in res10[0]['listing']), res10   # an after row is never cut
    assert verify(res10) == [], verify(res10)
    assert verify([dict(res10[0], refused={'before-session': 3})]), 'a refused count without its rows must fail verify'
    assert verify([dict(res10[0], refused=None)]), 'a run without its refused line must fail verify'
    # P1d after-end half: each part of the refused line has its own listed rows, checked on its own
    rl11 = rl[:1] + ['listed: refused-after-recording: answer late words [held by seq 2 in pass 1, margin 601.000] [after seq 2, time 9.000] fields held-after-file-end to missing-left-out/after-recording']
    res11 = [dict(name='x_0tabc.cast', line='check: wrong 0 duplicates 0 missing 0', lossy=[], listing=check_rows('x_0tabc.cast', rl11),
                  refused={'before-session': 1, 'after-recording': 1})]
    assert [x['column'] for x in res11[0]['listing']] == ['refused-before-session', 'refused-after-recording']
    assert verify(res11) == [], verify(res11)
    assert verify([dict(res11[0], refused={'before-session': 1, 'after-recording': 2})]), 'an after-recording count without its rows must fail'
    assert verify([dict(res11[0], refused={'before-session': 1})]), 'after-recording rows without their part must fail'
    assert verify([dict(res11[0], refused={'before-session': 2, 'after-recording': 0})]), 'rows of one part never count for the other'
    # P1d after-end half: the moved pairings line after the refused line, one row per moved pairing and per changed fate
    assert parse_moved(['check: x', 'refused before-session 0 after-recording 1', 'moved pairings 2 changed fates 1 changed items 4 passes 2']) == {'pairings': 2, 'fates': 1, 'items': 4, 'passes': 2}
    assert parse_moved(['check: x', 'refused before-session 0']) is None
    for odd in ('moved pairings 2', 'moved pairings 2 changed fates x changed items 0 passes 1', 'moved pairings 1 changed fates 0 changed items 0 passes 2 rounds 1', 'moved pairings 2 changed fates 1 passes 2'):
        try:
            parse_moved(['check: x', odd])
        except UnknownPart:
            continue
        raise AssertionError(f'a moved pairings line with an unknown or unread part must fail: {odd}')
    mv = ['listed: moved-pairing: Gap from 3 to 1, cause refused item 3 [seq 3, time 30.500] fields none to none',
          'listed: changed-fate: Gap cause dropped late candidate 5 [seq 4, time 31.500] fields none to wrong',
          'listed: changed-item: answer invented words [item 1] [after seq 1, time 10.000] fields missing to none']
    res12 = [dict(res11[0], listing=check_rows('x_0tabc.cast', rl11 + mv), moved={'pairings': 1, 'fates': 1, 'items': 1, 'passes': 2})]
    assert [x['column'] for x in res12[0]['listing']][-3:] == ['moved-pairing', 'changed-fate', 'changed-item'], res12[0]['listing']
    assert verify(res12) == [], verify(res12)
    # every row of the three kinds closes with the check fields its entry leaves and enters, the position stays readable
    got = [(x['column'], x['seq'], x['after'], x.get('fields')) for x in res12[0]['listing'][1:]]
    assert got == [('refused-after-recording', 2, True, ('held-after-file-end', 'missing-left-out/after-recording')),
                   ('moved-pairing', 3, False, ('none', 'none')), ('changed-fate', 4, False, ('none', 'wrong')),
                   ('changed-item', 1, True, ('missing', 'none'))], got
    assert verify([dict(res12[0], moved={'pairings': 0, 'fates': 1, 'items': 1, 'passes': 2})]), 'a moved-pairing row without its count must fail'
    assert verify([dict(res12[0], moved={'pairings': 1, 'fates': 0, 'items': 1, 'passes': 2})]), 'a changed-fate row without its count must fail'
    assert verify([dict(res12[0], moved={'pairings': 1, 'fates': 1, 'items': 0, 'passes': 2})]), 'a changed-item row without its count must fail'
    assert verify([dict(res12[0], moved=None)]), 'moved rows without a moved pairings line must fail'
    # a recording without a cut is untouched
    other = [dict(name='x_0tabc.cast', line=res[0]['line'], lossy=[], listing=check_rows('x_0tabc.cast', lines))]
    apply_cut(other); assert 'cut' not in other[0] and 'wrong 2' in other[0]['line']
    # a gate that compared nothing is VOID, never a pass
    assert void_results([]) and void_results([dict(line='skipped: transcript gone')]) and void_results([dict(line='TIMEOUT')])
    assert void_results([dict(line='check: wrong 0')]) is None
    two = [dict(line='check: wrong 0'), dict(line='TIMEOUT')]                 # one of two gave no check line
    assert void_results(two) is None and void_results(two, expect=2) and void_results(two, expect=1), 'an unnamed failed recording is VOID'
    res = [dict(name='a_0tone.cast', line='check: x'), dict(name='b_0ttwo.cast', line='skipped: transcript gone')]
    assert void_results(res, expect=1) and 'b_0ttwo' in void_results(res, expect=1)          # an unnamed recording that fails
    assert void_results(res, expect=1, skip=['0ttwo']) is None                                 # a named known skip
    assert void_results(res, expect=2, skip=['0ttwo'])                                         # too few check lines
    assert void_results([dict(name='a_0tone.cast', line='check: x')], expect=1, skip=['0tone'])   # a named skip that gave output
    assert void_results([dict(line='check: wrong 0')] * 2, expect=2) is None
    assert void_diff([], [mk('a', 1000)]) and void_diff([mk('a', 1000)], []) and void_diff([], [])
    assert void_diff([mk('a', 1000)], [mk('a', 1000)]) is None
    # the diff prints every row with its own seq: two rows of one key (same text and time, seq 7219 and 7229) are two lines, the totals stay
    two = [dict(rec='r', source='check', rule='x', column='duplicates', digest='aa', time=1.0, seq=q, head='h') for q in (7219, 7229)]
    lines, up, down = diff_lines([], two)
    assert (up, down, len(lines)) == (2, 0, 2) and 'seq 7219' in lines[0] and 'seq 7229' in lines[1], lines
    lines, up, down = diff_lines(two, two[:1] + [dict(two[1], seq=7300)])   # a shifted seq is no rise and no fall
    assert (up, down, lines) == (0, 0, []), lines
    # a partial rise (1 old row, 2 new rows of one key) names the seqs of both sides, and seqs sort as numbers (999 before 1000)
    lines, up, down = diff_lines(two[:1], two + [dict(two[0], seq=999)])
    assert (up, down) == (2, 0) and len(lines) == 3 and all('other side seq [7219]' in l for l in lines), lines
    assert [l.split(' seq ')[1].split(' ')[0] for l in lines] == ['999', '7219', '7229'], lines
    blk = [dict(two[0], block=1), dict(two[0], block=2)]
    assert diff_lines([blk[0]], [blk[1]])[1:] == (1, 1), 'the block id is part of the key'
    print('gate_listing self-test ok')


if __name__ == '__main__':
    import sys
    if sys.argv[1:2] == ['diff'] and len(sys.argv) == 4:
        old, new = read(sys.argv[2]), read(sys.argv[3])
        if void_diff(old, new):
            print(void_diff(old, new), file=sys.stderr); sys.exit(3)
        lines, up, down = diff_lines(old, new)
        for l in lines:
            print(l)
        print(f'risen {up} fallen {down}')
    else:
        self_test()
