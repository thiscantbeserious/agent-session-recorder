#!/usr/bin/env python3
"""Archive re-count of `agr transcript --check` (ADR 8, decision 42).

Usage: scripts/recount.py AGR_BINARY --pairs pairs.json [--extra extra.json] [--out run.json] [--jobs 1] [--coverage] [--compare old.json]

pairs.json is a list of [recording file name, [size, transcript path, by_id]], it holds local paths
and stays outside the repo. Every recording is checked against its session chain: the paired
transcript plus every other transcript of the same project folder that has 3 or more messages
inside the recording's wall clock window, ordered by first timestamp. Prints the per-class
table (reason, role) and the totals, `--compare` adds the column of an earlier run.
"""
import argparse, collections, concurrent.futures as cf, gzip, hashlib, json, os, re, shutil, subprocess, sys, tempfile, time

REC = os.path.expanduser('~/recorded_agent_sessions/claude/')


def header_window(path):
    op = gzip.open if path.endswith('.gz') else open
    with op(path, 'rt', errors='replace') as fh:
        head = json.loads(fh.readline())
        total = 0.0
        for line in fh:
            if line.startswith('['):
                total += json.loads(line)[0]
    start = head.get('timestamp', 0)
    return start, start + total


def stamps(path):
    out = []
    with open(path, errors='replace') as fh:
        for line in fh:
            m = re.search(r'"timestamp":"([^"]+)"', line)
            if m and ('"type":"user"' in line or '"type":"assistant"' in line):
                out.append(m.group(1))
    return out


def epoch(text):
    import datetime
    return datetime.datetime.fromisoformat(text.replace('Z', '+00:00')).timestamp()


EXTRA = {}  # recording name prefix -> session ids that no rule finds, loaded from --extra


def continues(path):
    """The session opens with the text Claude Code writes when a context-out session goes on."""
    with open(path, errors='replace') as fh:
        for line in fh:
            if '"type":"user"' in line and '"isSidechain":false' in line:
                return 'This session is being continued' in line
    return False


def typed_prompts(path):
    """The collapsed first 40 characters of every typed message of a transcript."""
    out = set()
    with open(path, errors='replace') as fh:
        for line in fh:
            if '"type":"user"' not in line:
                continue
            try:
                d = json.loads(line)
            except ValueError:
                continue
            c = d.get('message', {}).get('content')
            if d.get('type') == 'user' and not d.get('isSidechain') and isinstance(c, str) and c.strip() and not c.startswith('<'):
                out.add(norm(c))
    return out


def norm(text):
    return ' '.join(text.replace('`', '').split())[:40]


def drawn_prompts(agr, recording):
    """The user turns of the converted recording, normalised the same way."""
    out = subprocess.run([agr, 'transcript', REC + recording], capture_output=True, text=True).stdout
    drawn = set()
    for line in out.splitlines():
        try:
            e = json.loads(line)
        except ValueError:
            continue
        if e.get('role') == 'user':
            drawn.add(norm(e.get('text', '')))
    return drawn


def chain(agr, recording, transcript):
    """The paired transcript, the continuation sessions of its folder (a `This session is being
    continued` opening, joined to the session that ended last before it) and the other sessions
    of the folder or the named extras that the recording draws: 3 or more of their typed messages
    (1 for an extra) are turns of the recording. Foreign sessions that only overlap in time stay
    out. Ordered by first timestamp."""
    start, end = header_window(REC + recording)
    folder = os.path.dirname(transcript)
    paths = [os.path.join(folder, n) for n in os.listdir(folder) if n.endswith('.jsonl')]
    times = {p: [epoch(t) for t in stamps(p)] for p in paths}
    paths = [p for p in paths if times[p]]
    members = {transcript}
    drawn = drawn_prompts(agr, recording)
    extras = [i for key, ids in EXTRA.items() if recording.startswith(key) for i in ids]
    for p in paths:
        if p == transcript:
            continue
        inside = [t for t in times[p] if start <= t <= end]
        extra = any(os.path.basename(p).startswith(i) for i in extras)
        drawn_here = len(typed_prompts(p) & drawn) if (len(inside) >= 3 or extra) else 0
        if drawn_here >= (1 if extra else 3):
            members.add(p)
    for p in paths:
        if p not in members and continues(p):
            before = [q for q in paths if q != p and times[q][-1] <= times[p][0] + 3600]
            prev = max(before, key=lambda q: times[q][-1], default=None)
            if prev in members:
                members.add(p)
    return sorted(members, key=lambda p: times[p][0])


# Silent loss: texts a rule dropped that no turn or gap shows. Needs a binary with
# --debug-unshown. The texts are read at run time only, nothing is stored or printed.
GLYPH = '✢✳✶✻✽·*●○◐◑◒◓⏺✱'
# Whole-row chrome only, anchored to the real row shape. A row that merely contains such a part
# is content and stays. A row that only looks like chrome by a loose shape (banner, status,
# effort, hint) is LOOSE: a body emptied through it is `unprobed`, never `chrome`.
# The tail of a spinner row: segments joined by ` · `, each one of the shapes Claude Code draws.
# Any other parenthetical (an explanation, a count of work) is not the spinner's, so it is loose.
_SEGMENT = (r'(?:\d+h? ?\d*m? ?\d*s|[↑↓] [\d.]+k? tokens|(?:still )?thinking(?: with \w+ effort)?'
            r'|thought for \d+s|running [^·()]+?(?: \d+/\d+)?|\d+/\d+)')
SPINNER_TAIL = rf'\({_SEGMENT}(?: · {_SEGMENT})*\)'
STRICT_CHROME = [re.compile(p) for p in (
    rf"[{GLYPH}] ?[A-Za-zÀ-ÿ'-]+…( ?{SPINNER_TAIL})?",
    r'⎿\s+Tip: .*', r'Running \d+ shell commands?…', r'copied \d+ chars to clipboard',
    r'[─━]+( \d+ new messages? [─━]+)?', r'\d+ new messages?( \(click\))? ↓',
    r'✻ [A-Z][a-z]+ for [\dhms ]+(·.*)?',
)]
LOOSE_CHROME = [re.compile(p) for p in (
    rf"[{GLYPH}] ?[A-Za-zÀ-ÿ'-]+…( ?\(.*\))?",
    r'Usage limit (reached|reset)\b.*', r'[◐◑◒◓] \w+ · /effort',
    r'\(?(esc to \w+|ctrl\+\w+ to \w+)\)?',
    r'[▗▖▘▝ ]+Claude Code v[\d.]+', r'\d+ awaiting input · \d+ working',
)]
TIMER_SUFFIX = re.compile(r'(\s·\s\d+h? ?\d*m? ?\d*s|\s\(\d+h? ?\d*m? ?\d*s\))$')
PILL_SUFFIX = re.compile(r'\s*\d+ new messages?( \(click\))? ↓$')
LOSS_CLASSES = ('call', 'answer', 'prompt', 'teammate', 'other')
LOSS_COLUMNS = LOSS_CLASSES + ('unprobed', 'partly', 'covered', 'superseded')
CHUNK = 24


def has_unshown_flag(agr):
    help_text = subprocess.run([agr, 'transcript', '--help'], capture_output=True, text=True).stdout
    return '--debug-unshown' in help_text


HOME_PATH = re.compile(r'/(?:Users|home)/[^/\s]+/')


def squeeze(text):
    """The one normalisation of every side: home paths as `~/` (the screen shortens them), no
    whitespace, markdown marks or ellipsis."""
    return re.sub(r'[\s`*…]+', '', HOME_PATH.sub('~/', text))


def read_lines(path):
    with open(path, errors='replace') as fh:
        yield from fh


def string_values(value):
    """Every string of a tool input or result as it was typed, not as JSON escapes it."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, dict):
        return [t for v in value.values() for t in string_values(v)]
    if isinstance(value, list):
        return [t for v in value for t in string_values(v)]
    return []


def transcript_text(paths):
    """Every text and tool input of the chain, normalised like the listing."""
    parts = []
    for path in paths:
        for line in read_lines(path):
            try:
                d = json.loads(line)
            except ValueError:
                continue
            msg = d.get('message')
            content = msg.get('content') if isinstance(msg, dict) else d.get('content')
            if isinstance(content, str):
                parts.append(content)
            elif isinstance(content, list):
                for b in content:
                    if isinstance(b, dict):
                        parts.append(b.get('text') or b.get('thinking') or '')
                        if b.get('type') == 'tool_use':
                            parts.extend(string_values(b.get('input')))
                        if b.get('type') == 'tool_result':
                            parts.extend(string_values(b.get('content')))
    return squeeze(' '.join(parts).replace('\\n', ' '))


def loss_class(row):
    if re.match(r'^(Teammate @|Another Claude session|› Message from @)', row['text']):
        return 'teammate'
    return {'Tool': 'call', 'Assistant': 'answer', 'User': 'prompt'}.get(row.get('kind'), 'other')


def content_rows(raw):
    """The rows of a dropped block that are not whole-row chrome, whether any row was removed,
    and whether one of them was removed by a loose shape."""
    kept, removed, loose = [], False, False
    for row in raw.split('\n'):
        row = TIMER_SUFFIX.sub('', PILL_SUFFIX.sub('', row.strip()))
        if not row:
            continue
        if any(p.fullmatch(row) for p in STRICT_CHROME):
            removed = True
        elif any(p.fullmatch(row) for p in LOOSE_CHROME):
            removed = loose = True
        else:
            kept.append(row)
    return kept, removed, loose


def shown_fraction(body, out):
    """The share of the body's chunks that the output holds, each after the one before it. A tail
    shorter than a chunk is checked by one more chunk that ends at the end of the body, it must
    start where it starts in the body: inside the text matched before it, not earlier."""
    full = [body[i:i + CHUNK] for i in range(0, max(1, len(body) - CHUNK + 1), CHUNK)]
    pos, hit = 0, 0
    for c in full:
        at = out.find(c, pos)
        if at >= 0:
            hit += 1
            pos = at + len(c)
    total = len(full)
    if len(body) > CHUNK and (len(body) - CHUNK) % CHUNK:
        total += 1
        overlap = len(full) * CHUNK - (len(body) - CHUNK)
        start = max(0, pos - overlap)
        if pos > 0 and out.startswith(body[-CHUNK:], start):
            hit += 1
    return hit / total


def probes_of(raw, body):
    """Strings to look for in the transcript. A tool row is probed by the first row of its command
    (`⎿ $ cmd`) or of its argument (`Name(arg`), because the rest of the block is layout and
    output. Other texts use two 30-character slices of the body."""
    for row in raw.split('\n'):
        m = re.search(r'⎿\s+\$ (.*)', row) or re.match(r'[\s⏺]*\w+\((.*)', row)
        if m:
            probe = squeeze(m.group(1))
            if len(probe) >= 8:
                return [probe[:30]]
    probe = body
    if len(probe) < 30:
        return [probe] if len(probe) >= 8 else []
    return [probe[i:i + 30] for i in (3, len(probe) // 2)]


COVERAGE_KIND = {'call': 'call', 'answer': 'answer', 'prompt': 'prompt'}


def load_coverage(path):
    """The transcript positions the check covers (AGR_CHECK_COVERAGE of the binary): one line per
    prompt, answer part and call, `how` is turn, gap or none, `fold` that only a group row count
    can show the call."""
    entries = []
    for line in read_lines(path):
        try:
            d = json.loads(line)
        except ValueError:
            continue
        entries.append((d.get('kind'), squeeze(d.get('text') or '').lower(), d.get('how'), bool(d.get('fold'))))
    return entries


def coverage_status(entries, kind, probes):
    """covered: every transcript position the probe names is paired with a turn or gap.
    superseded: the same, and a call that only a group row can show (decision 40, the running row
    was replaced by its finished form). loss: a position is in no turn and no gap. None: no
    position found, stays counted as loss. All matching positions must be covered, so one
    uncovered repeat of a command counts."""
    hits = [(how, fold) for k, text, how, fold in entries
            if k == kind and any(p.lower() in text for p in probes)]
    if not hits:
        return None
    if any(how == 'none' for how, _ in hits):
        return 'loss'
    return 'superseded' if kind == 'call' and any(fold for _, fold in hits) else 'covered'


def silent_loss(unshown_path, out_path, files, coverage=None):
    """Per drop rule and class, the distinct dropped texts that the turns and gaps do not hold
    whole. real: under half shown and the transcript has it (a probe of the kept rows hits, so
    whole-row chrome cut away from it changes nothing). unprobed: under half shown with no probe
    hit, or half shown or more with chrome rows cut from it. partly: half or more but not all shown. A
    fully shown or pure chrome text is counted under `shown` and `chrome`. Distinct is by the full
    normalised body, so only exact repeats (the timer ticks of one running row) count once."""
    out = squeeze(' '.join(json.loads(l).get('text', '') for l in read_lines(out_path) if l.strip()))
    transcript = transcript_text(files)
    seen = collections.defaultdict(set)
    counts = collections.Counter()
    for line in read_lines(unshown_path):
        row = json.loads(line)
        rows, removed, loose = content_rows(row.get('raw') or row['text'])
        body = squeeze(' '.join(rows))
        if not body and not loose:
            counts['chrome'] += 1
            continue
        if not body:
            key = (row['rule'], 'unprobed')
            digest = hashlib.sha1(row['text'].encode()).hexdigest()
            if digest not in seen[key]:
                seen[key].add(digest)
                counts['/'.join(key)] += 1
            continue
        fraction = shown_fraction(body, out)
        if fraction == 1.0:
            counts['shown'] += 1
            continue
        probes = probes_of(row.get('raw') or row['text'], body)
        if fraction < 0.5 and any(p in transcript for p in probes):
            column = loss_class(row)
            if coverage is not None and column in COVERAGE_KIND:
                status = coverage_status(coverage, COVERAGE_KIND[column], probes)
                if status in ('covered', 'superseded'):
                    column = status
        elif fraction < 0.5 or removed:
            column = 'unprobed'
        else:
            column = 'partly'
        key = (row['rule'], column)
        digest = hashlib.sha1(body.encode()).hexdigest()
        if digest not in seen[key]:
            seen[key].add(digest)
            counts['/'.join(key)] += 1
    return dict(counts)


def loss_table(results):
    """Rule rows, column counts summed over the recordings."""
    table = collections.defaultdict(collections.Counter)
    for r in results:
        for key, n in (r.get('silent') or {}).items():
            if '/' in key:
                rule, column = key.rsplit('/', 1)
                table[rule][column] += n
    return table


def print_loss(results):
    table = loss_table(results)
    print('silent loss, distinct dropped texts the turns and gaps do not hold whole, per drop rule:')
    print(f'{"rule":24}' + ''.join(f'{c:>11}' for c in LOSS_COLUMNS))
    for rule in sorted(table):
        print(f'{rule:24}' + ''.join(f'{table[rule][c]:>11}' for c in LOSS_COLUMNS))
    print(f'{"all":24}' + ''.join(f'{sum(t[c] for t in table.values()):>11}' for c in LOSS_COLUMNS))
    shown = sum((r.get('silent') or {}).get('shown', 0) for r in results)
    chrome = sum((r.get('silent') or {}).get('chrome', 0) for r in results)
    print(f'not counted above: fully shown {shown}, pure chrome {chrome}')
    skipped = collections.Counter(r['silent_skipped'] for r in results if r.get('silent_skipped'))
    measured = sum(1 for r in results if r.get('silent') is not None)
    print(f'silent loss measured on {measured} of {len(results)} recordings, skipped: {dict(skipped) or "none"}')


def run_one(agr, name, paired, loss=False, coverage=False):
    files = chain(agr, name, paired[1])
    scratch = tempfile.mkdtemp(prefix='recount-') if loss else None
    try:
        out_path = os.path.join(scratch, 'turns.jsonl') if loss else '/dev/null'
        unshown_path = os.path.join(scratch, 'unshown.jsonl') if loss else None
        cmd = [agr, 'transcript', REC + name, '-o', out_path]
        if loss:
            cmd += ['--debug-unshown', unshown_path]
        for f in files:
            cmd += ['--check', f]
        t0 = time.time()
        timed_out = False
        env = dict(os.environ)
        cover_path = os.path.join(scratch, 'coverage.jsonl') if loss and coverage else None
        if cover_path:
            env['AGR_CHECK_COVERAGE'] = cover_path
        try:
            out = subprocess.run(cmd, capture_output=True, text=True, errors='replace', timeout=600, env=env).stderr
        except subprocess.TimeoutExpired:
            out, timed_out = 'TIMEOUT', True
        silent, skipped = None, None
        if loss:
            if timed_out:
                skipped = 'timeout'
            else:
                try:
                    covered = load_coverage(cover_path) if cover_path and os.path.exists(cover_path) else None
                    silent = silent_loss(unshown_path, out_path, files, covered)
                except OSError:
                    skipped = 'unreadable'
                except ValueError:
                    skipped = 'bad listing'
    finally:
        if scratch:
            shutil.rmtree(scratch, ignore_errors=True)
    lines = out.splitlines()
    return dict(
        silent=silent, silent_skipped=skipped,
        name=name, chain=files, secs=round(time.time() - t0, 1),
        line=next((l for l in lines if l.startswith('check:')), out[:150]),
        lossy=[l for l in lines if l.startswith(('rows not kept:', 'replaced rows by fate:'))],
        problems=[l for l in lines if not l.startswith(('check:', 'rows not kept:', 'replaced rows by fate:')) and 'versions:' not in l[:12]],
    )


def classes(results):
    c = collections.Counter()
    for r in results:
        for p in r['problems']:
            m = re.match(r'([a-z ]+): (User|Assistant|Tool|Thinking|Gap) ', p)
            if m:
                c[(m[1], m[2])] += 1
            elif p.startswith('missing:'):
                c[('missing', p.split()[1])] += 1
            elif p.startswith('group rows'):
                c[('uncovered run', '')] += 1
    return c


def totals(results):
    num = lambda r, k: int(m[1]) if (m := re.search(k + r' (\d+)', r['line'])) else 0
    return {k: sum(num(r, k) for r in results) for k in ('wrong', 'duplicates', 'missing')}


def fate_totals(results):
    c = collections.Counter()
    for r in results:
        for l in r['lossy']:
            if l.startswith('replaced rows by fate:'):
                for m in re.finditer(r'([a-z:-]+) (\d+)', l):
                    c[m[1]] += int(m[2])
    return c


def lossy_totals(results):
    c = collections.Counter()
    for r in results:
        for l in r['lossy']:
            for m in re.finditer(r'([a-z-]+) (\d+) \(shown nowhere (\d+)\)', l):
                c[m[1]] += int(m[3])
    return c


def self_test():
    """`recount.py --selftest`: the chrome and chunk rules on made-up rows, no recordings."""
    kinds = lambda raw: content_rows(raw)[1:]  # (removed, loose)
    assert content_rows('✢ Nebulizing…')[0] == [] and kinds('✢ Nebulizing…') == (True, False)
    for tail in ('(3s · ↓ 5 tokens)', '(2m 59s · ↓ 12.7k tokens · thought for 2s)', '(running PostToolUse hook · 9m 40s)',
                 '(running PreToolUse hooks… 0/2 · 16s · ↑ 6.9k tokens)', '(1m 5s · ↓ 2.5k tokens · still thinking with medium effort)',
                 '(9s · thinking)'):
        assert kinds('✢ Nebulizing… ' + tail) == (True, False), tail
    # a real row with its own parenthetical is loose: emptied, it is unprobed, never chrome
    assert kinds('● Summary… (3s of work)') == (True, True)
    assert kinds('● Word… (this explains the thing)') == (True, True)
    assert content_rows('The Claude Code v2.1 notes say x')[0] == ['The Claude Code v2.1 notes say x']
    body = 'a' * 24 + 'b' * 6
    assert shown_fraction(body, body) == 1.0
    assert shown_fraction(body, 'a' * 24 + 'zzzzzz') == 0.5
    assert shown_fraction(body, 'a' * 20 + 'b' * 6 + 'qqqq' + 'a' * 24 + 'zzzzzz') == 0.5
    cov = [('call', squeeze('git status --short').lower(), 'turn', False),
           ('call', squeeze('cargo test').lower(), 'turn', True),
           ('call', squeeze('ls -la').lower(), 'none', False),
           ('call', squeeze('ls -la').lower(), 'turn', False),
           ('answer', squeeze('it works').lower(), 'gap', False)]
    assert coverage_status(cov, 'call', ['gitstatus--short']) == 'covered'
    assert coverage_status(cov, 'call', ['cargotest']) == 'superseded'
    assert coverage_status(cov, 'call', ['ls-la']) == 'loss'      # one uncovered repeat counts
    assert coverage_status(cov, 'call', ['unknown']) is None
    assert coverage_status(cov, 'answer', ['itworks']) == 'covered'
    print('selftest ok')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('agr', nargs='?')
    ap.add_argument('--pairs', help='pair list, kept outside the repo (it holds local paths)')
    ap.add_argument('--extra', help='JSON object: recording name prefix -> session ids the chain rules do not find')
    ap.add_argument('--out', default='/tmp/recount.json')
    ap.add_argument('--jobs', type=int, default=1, help='recordings at once, the default is one so the machine stays usable')
    ap.add_argument('--compare')
    ap.add_argument('--selftest', action='store_true')
    ap.add_argument('--coverage', action='store_true', help='split real calls, answers and prompts by the check coverage dump (binary with AGR_CHECK_COVERAGE)')
    a = ap.parse_args()
    os.nice(19)
    if a.selftest:
        return self_test()
    if not (a.agr and a.pairs):
        ap.error('the binary and --pairs are required')
    if a.extra:
        EXTRA.update(json.load(open(a.extra, errors='replace')))
    pairs = [(n, b) for n, b in json.load(open(a.pairs, errors='replace')) if b]
    with cf.ThreadPoolExecutor(a.jobs) as pool:
        loss = has_unshown_flag(a.agr)
        results = list(pool.map(lambda p: run_one(a.agr, *p, loss=loss, coverage=a.coverage), pairs))
    json.dump(results, open(a.out, 'w'), indent=1)
    new = classes(results)
    old = classes(json.load(open(a.compare, errors='replace'))) if a.compare else None
    print(f'{"class":32} {"now":>6}' + (f' {"before":>7}' if old else ''))
    for k in sorted(new.keys() | (old.keys() if old else set()), key=lambda k: -new[k]):
        print(f'{" ".join(k):32} {new[k]:>6}' + (f' {old[k]:>7}' if old else ''))
    print({k: sum(int(m[1]) for r in results if (m := re.search(k + r' (\d+)', r['line']))) for k in ('earlier-version-gaps', 'queued-preview-gaps')})
    print(totals(results), 'shown-nowhere rows:', dict(lossy_totals(results)))
    print('replaced rows by fate (distinct texts):', dict(fate_totals(results)))
    if loss:
        print_loss(results)
    else:
        print('silent loss: not measured, the binary has no --debug-unshown')
    print('chains of more than one file:', sum(len(r['chain']) > 1 for r in results), 'of', len(results))


main()
