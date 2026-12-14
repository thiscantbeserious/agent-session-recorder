#!/usr/bin/env python3
"""The silent-loss gauge of `scripts/recount.py`: which texts a drop rule kept out of the turns and
gaps, whether the Claude transcript holds them, and whether the check covers them.

Needs a binary with `--debug-unshown`, and with `AGR_CHECK_COVERAGE` for the coverage split. The
texts are read at run time only, nothing is stored. `python3 -I scripts/loss_gauge.py` runs the
self-test on made-up rows, no recordings.
"""
import collections, hashlib, json, os, re, subprocess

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
# the hook message only as the FIRST segment, letters and spaces (and dots), then the measured segments
_HOOK = r"[A-Za-z][A-Za-z .'-]*… \d+/\d+"
SPINNER_TAIL = rf'\((?:{_HOOK} · )?{_SEGMENT}(?: · {_SEGMENT})*\)'
# the row may be cut by the screen width before the closing bracket
SPINNER_TAIL_CUT = rf'\((?:{_HOOK} · )?{_SEGMENT}(?: · {_SEGMENT})*\)?'
# a running summary: comma-joined counts of a known noun ("Reading 3 files, running 1 shell command"),
# never a bare verb with any digit, that is prose
_COUNT = (r'(?:[Rr]eading|[Rr]unning|[Ss]earching for|[Ww]riting|[Ll]isting|[Cc]alling|[Rr]ecalling|[Ee]diting|[Ff]etching|[Cc]reating)'
          r' \d+ (?:files?|shell commands?|commands?|patterns?|directories|memories|URLs?|pages?|edits?|searches)')
STRICT_CHROME = [re.compile(p) for p in (
    rf"[{GLYPH}] ?(?:[A-Za-zÀ-ÿ'-]+|Running \w+ hooks?)…( ?{SPINNER_TAIL_CUT})?",
    rf"{_COUNT}(?:, {_COUNT})*(?: · \d+h? ?\d*m? ?\d*s)?…",
    r'⎿\s+Tip: .*', r'Running \d+ shell commands?…', r'copied \d+ chars to clipboard',
    r'[─━]+( \d+ new messages? [─━]+)?', r'\d+ new messages?( \(click\))? ↓',
    r'✻ [A-Z][a-z]+ for [\dhms ]+(·.*)?',
    rf'[{GLYPH}] [^·()]+ · Retrying in \d+s · attempt \d+/\d+',
    r'⎿\s+Initializing…',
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
LOSS_COLUMNS = LOSS_CLASSES + ('unprobed', 'partly', 'covered', 'superseded', 'outside', 'unproven')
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


def descriptions(paths):
    """Per tool call of the chain with a `description` input: (the first word without its final
    word, the squeezed rest), counted. Claude Code draws the running label as that description with
    the first verb in `-ing` form (`Run all gates` is drawn `Running all gates`)."""
    found = collections.Counter()
    for path in paths:
        for line in read_lines(path):
            try:
                d = json.loads(line)
            except ValueError:
                continue
            msg = d.get('message')
            for b in (msg.get('content') if isinstance(msg, dict) else None) or []:
                text = b.get('input', {}).get('description') if isinstance(b, dict) and b.get('type') == 'tool_use' and isinstance(b.get('input'), dict) else None
                if isinstance(text, str) and ' ' in text.strip():
                    first, rest = text.strip().split(None, 1)
                    found[(first.lower(), squeeze(rest))] += 1
    return found


def gerunds(verb):
    """The `-ing` forms of one verb: Run is Running, Write is Writing, Verify is Verifying, Lie is
    Lying. The label's first word must be one of them exactly, never a prefix match."""
    forms = {verb + 'ing', verb + verb[-1:] + 'ing'}
    if verb.endswith('e') and not verb.endswith('ee'):
        forms.add(verb[:-1] + 'ing')
    if verb.endswith('ie'):
        forms.add(verb[:-2] + 'ying')
    return forms


def label_key(row):
    """The (verb stem, squeezed rest) a drawn running label stands for, None for any other row."""
    m = re.fullmatch(r'([A-Z][a-z]{2,}ing) (\S.*)', row.strip())
    return (m.group(1).lower(), squeeze(m.group(2))) if m else None


def loss_class(row):
    if re.match(r'^(Teammate @|Another Claude session|› Message from @)', row['text']):
        return 'teammate'
    return {'Tool': 'call', 'Assistant': 'answer', 'User': 'prompt'}.get(row.get('kind'), 'other')


def drop_timers(text):
    """The output text as the dropped rows are cut in `content_rows`: the running timer at the end
    of each row left out and every whole-row strict chrome row (a spinner, `Running 1 shell
    command…`) left out, so a running block compares equal on both sides. Loose chrome shapes stay."""
    rows = (TIMER_SUFFIX.sub('', PILL_SUFFIX.sub('', row.strip())) for row in text.split('\n'))
    return '\n'.join(r for r in rows if not any(p.fullmatch(r) for p in STRICT_CHROME))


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
    if body in out:   # the whole body in one run: the greedy chunk walk below can miss it after an earlier look-alike
        return 1.0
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
        if not m:
            # `Reading <file> · 2s`: the screen may show a relative name, the file name is the probe
            named = re.match(r'[\s⏺]*Reading ([^\s·]+)', row)
            if named and len(os.path.basename(named.group(1))) >= 8:
                return [squeeze(os.path.basename(named.group(1)))]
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
    prompt, answer part and call. `how` is turn, gap or none, `reason` tells why a none is one,
    `fold` that only a group row count can show the call."""
    entries = []
    for line in read_lines(path):
        try:
            d = json.loads(line)
        except ValueError:
            continue
        entries.append((d.get('kind'), squeeze(d.get('text') or '').lower(), d.get('how'),
                        d.get('reason') or '', bool(d.get('fold'))))
    return entries


def coverage_status(entries, kind, probes):
    """Every transcript position the probe names, by its own line:
    turn or gap: covered. none, folded: superseded (decision 40, a group row holds the call).
    none, never_drawn / after_recording: outside, the screen cannot show it.
    none, before_recording_unproven (or the older before_recording): unproven, possible loss,
    its own column, never outside.
    none, missing (or no reason): loss. One loss line makes the text loss, so an uncovered repeat
    of a command counts. No position found: None, stays counted as loss."""
    states = set()
    for k, text, how, reason, fold in entries:
        if k != kind or not any(p.lower() in text for p in probes):
            continue
        if how in ('turn', 'gap'):
            states.add('superseded' if kind == 'call' and fold else 'covered')
        elif reason == 'folded':
            states.add('superseded')
        elif reason in ('before_recording', 'before_recording_unproven'):
            states.add('unproven')   # possible loss, the dump did not prove it was off screen
        elif reason in ('never_drawn', 'after_recording'):
            states.add('outside')
        else:
            states.add('loss')
    if not states:
        return None
    for state in ('loss', 'unproven', 'outside', 'superseded', 'covered'):
        if state in states:
            return state


COMMAND_ROW = re.compile(r'⎿\s+\$ |^[\s⏺]*\w+\(')


def command_tail_only(raw, out):
    """True when the output holds the head of the command row and every other row whole, so only
    the cut tail of the command is missing. Any other lost row keeps the text partly."""
    rows = content_rows(raw)[0]
    first = next((i for i, r in enumerate(rows) if COMMAND_ROW.search(r)), None)  # the one row probes_of picks
    cmd = [] if first is None else [rows[first]]
    rest = squeeze(' '.join(r for i, r in enumerate(rows) if i != first))
    head = probes_of(raw, squeeze(' '.join(rows)))
    return bool(cmd and head and head[0] in out and (not rest or shown_fraction(rest, out) == 1.0))


# a row the screen cut with `…`, then the bracket of its call or the timer of its tool: `Name(arg…)`,
# `command text… (1m 25s · 3 lines)`
CUT_HEAD = re.compile(r'^(?P<stem>.*?)…(?: \([^()]*\)|\))?$')
MIN_STEM = 20


TICK = re.compile(r'\s·\s\d+h? ?\d*m? ?\d*s|\s\(\d+h? ?\d*m? ?\d*s(?: · \d+ lines?)?\)')


def stem_probe(stem):
    """The command a cut row stands for: after `Name(` or `$ `, so the coverage dump can name it."""
    m = re.match(r'[\s⏺]*\w+\((.*)', stem) or re.search(r'⎿\s+\$ (.*)', stem)
    return squeeze(m.group(1)) if m else squeeze(stem)


def in_order(needles, out):
    """True when the needles `(text, gap)` stand in the output one after the other in one block:
    the next one starts at most `gap` characters after the end of the one before. The gap of a cut
    head (the stem) is the length of the rest of its command that the dump holds, the gap of every
    other row is 0. A row that only equals text of the next call does not count."""
    for start in (m.start() for m in re.finditer(re.escape(needles[0][0]), out)):
        end, gap = start + len(needles[0][0]), needles[0][1]
        for n, next_gap in needles[1:]:
            at = out.find(n, end)
            if at < 0 or at - end > gap:
                break
            end, gap = at + len(n), next_gap
        else:
            return True
    return False


def rest_of_command(coverage, probe):
    """The most characters that follow the probe in the command of a covered call (plus the closing
    bracket), 0 when no call holds it: where the output rows of the block start."""
    return max((len(t) - t.index(probe.lower()) - len(probe) + 2 for k, t, how, _, _ in coverage
                if k == 'call' and how in ('turn', 'gap') and probe.lower() in t), default=0)


def longer_forms_cover(raw, out, claimed, coverage):
    """True when every row of the text that the output lacks is a row the screen cut with `…`, the
    output holds a longer form of each, and the rows of the text stand in the output in order in
    one place (`in_order`, a row that only equals text of another call does not count). The check
    coverage dump must say covered or superseded for every call of the transcript that has the head
    (one missing or unproven line keeps the text partly), without the dump the text stays partly.
    Count guard: `claimed` holds per stem the texts that already used one longer form. One longer
    form excuses one text, so a second call with the same head stays partly. Texts that differ only
    by their timers are the ticks of one running call, they share the one excuse, like the gauge
    already counts exact repeats once. A row that is not such a row, or a stem under MIN_STEM
    characters, keeps the text partly."""
    if coverage is None:
        return False
    rows = content_rows(raw)[0]
    tick = squeeze(TICK.sub('', ' '.join(rows)))
    stems, needles = set(), []
    for row in rows:
        m = CUT_HEAD.match(row.strip())
        stem = squeeze(m.group('stem')) if m else ''
        if m and len(stem) >= MIN_STEM and stem in out and squeeze(row) not in out:
            stems.add(stem)
            needles.append((stem, rest_of_command(coverage, stem_probe(stem))))
        elif squeeze(row) in out:
            needles.append((squeeze(row), 0))
        else:
            return False
    if not stems or not in_order([n for n in needles if n[0]], out):
        return False
    for stem in stems:
        if coverage_status(coverage, 'call', [stem_probe(stem)]) not in ('covered', 'superseded'):
            return False
    if any(tick not in claimed[s] and len(claimed[s]) + 1 > out.count(s) for s in stems):
        return False
    for s in stems:
        claimed[s].add(tick)
    return True


def missing_label(raw, out, labels):
    """True when a row of the text is a running label that a call description of the transcript
    names and that the output does not hold: the label is transcript text and it is lost."""
    for row in content_rows(raw)[0]:
        key = label_key(row)
        if key and squeeze(row) not in out and any(k[1] == key[1] and key[0] in gerunds(k[0]) for k in labels):
            return True
    return False


WHOLE_ROW = re.compile(r'^(?:[\s⏺]*\w+\(|⎿\s+\$ )(?P<arg>[^…]*?)\)?$')


def tie_status(coverage, kind, raw, probes):
    """coverage_status for the tie of shown and superseded. A row that shows its command without
    a `…` cut (`Name(arg)` or `⎿ $ cmd`) names the command: then only the dump lines of the calls
    whose command starts with it count (a wrapped command shows only its first row, so a longer
    command still counts). Two calls that share their first 30 characters but differ are told
    apart, two calls with the identical command stay both candidates, a lost one makes the status
    loss. A cut row, or a command the dump has no line for, keeps the coarse probes, which only
    over-count."""
    row = next((m for r in [x for x in raw.split('\n') if x.strip()][:2] if (m := WHOLE_ROW.match(r.strip()))), None)
    exact = squeeze(row.group('arg')).lower() if row else ''
    if len(exact) >= 8 and kind == 'call':
        lines = [e for e in coverage if e[0] == kind and e[1].startswith(exact)]
        if lines:
            return coverage_status(lines, kind, [exact])
    return coverage_status(coverage, kind, probes)


def coverage_proves(coverage, row, probes, raw=''):
    """The dump says covered or superseded for EVERY transcript position the probes name (one
    loss, unproven or missing line makes it false, no dump or no position as well). Only calls,
    answers and prompts have positions. A text that is equal to the output only once the timers
    are stripped counts as shown on this proof alone: the same command run twice, one run lost,
    has a loss line in the dump."""
    column = loss_class(row)
    return (coverage is not None and column in COVERAGE_KIND
            and tie_status(coverage, COVERAGE_KIND[column], raw, probes) in ('covered', 'superseded'))


def silent_loss(unshown_path, out_path, files, coverage=None):
    """Per drop rule and class, the distinct dropped texts that the turns and gaps do not hold
    whole. real: under half shown and the transcript has it (a probe of the kept rows hits, so
    whole-row chrome cut away from it changes nothing). unprobed: under half shown with no probe
    hit, or half shown or more with chrome rows cut from it. partly: half or more but not all shown. A
    fully shown or pure chrome text is counted under `shown` and `chrome`. Distinct is by the full
    normalised body, so only exact repeats (the timer ticks of one running row) count once."""
    texts = [json.loads(l).get('text', '') for l in read_lines(out_path) if l.strip()]
    out = squeeze(' '.join(texts))
    out_clean = squeeze(' '.join(drop_timers(t) for t in texts))   # only for a text the dump proves
    transcript = transcript_text(files)
    seen = collections.defaultdict(set)
    counts = collections.Counter()
    claimed, labels = collections.defaultdict(set), descriptions(files)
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
        probes = probes_of(row.get('raw') or row['text'], body)
        if fraction < 1.0 and shown_fraction(body, out_clean) == 1.0 and coverage_proves(coverage, row, probes, row.get('raw') or row['text']):
            counts['shown-stripped'] += 1   # shown only without the running timers and chrome rows of the output
            fraction = 1.0
        kind = COVERAGE_KIND.get(loss_class(row))
        if fraction == 1.0 and kind and coverage is None:
            counts['/'.join((row['rule'], 'partly'))] += 1   # no dump, equal text is no proof, a second fence behind recount
            continue
        if fraction == 1.0 and kind and coverage is not None and tie_status(coverage, kind, row.get('raw') or row['text'], probes) in ('loss', 'unproven'):
            counts['shown-but-dump-loss'] += 1   # equal text is no proof: a call, answer or prompt with these words is uncovered in the dump
            fraction = 0.0
        if fraction == 1.0:
            counts['shown'] += 1
            continue
        if fraction < 0.5 and any(p in transcript for p in probes):
            column = loss_class(row)
            if coverage is not None and column in COVERAGE_KIND:
                status = coverage_status(coverage, COVERAGE_KIND[column], probes)
                if status in ('covered', 'superseded', 'outside', 'unproven'):
                    column = status
        elif fraction < 0.5 or removed:
            column = 'unprobed'
        else:
            column = 'partly'
            # A running tool row shows its whole command, the finished row cuts it: the call is in
            # the output with its head, so the longer running view is the superseded fate.
            raw = row.get('raw') or row['text']
            if loss_class(row) == 'call' and missing_label(raw, out, labels):
                column = 'call'
            elif loss_class(row) == 'call' and (
                    (command_tail_only(raw, out) and coverage is not None and tie_status(coverage, 'call', raw, probes) not in ('loss', 'unproven')) or (
                    hashlib.sha1(body.encode()).hexdigest() in seen[(row['rule'], 'superseded')]
                    or longer_forms_cover(raw, out, claimed, coverage))):
                column = 'superseded'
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


def skipped_by_reason(results):
    """How many recordings of a run have no silent-loss measure, by reason: transcript-gone (Claude
    Code removed it), no-coverage (no dump), timeout, unreadable, bad listing. A total that falls
    between two runs is explained by this line."""
    return collections.Counter(r['silent_skipped'] for r in results if r.get('silent_skipped'))


def print_loss(results):
    table = loss_table(results)
    print('silent loss, distinct dropped texts the turns and gaps do not hold whole, per drop rule:')
    print(f'{"rule":24}' + ''.join(f'{c:>11}' for c in LOSS_COLUMNS))
    for rule in sorted(table):
        print(f'{rule:24}' + ''.join(f'{table[rule][c]:>11}' for c in LOSS_COLUMNS))
    print(f'{"all":24}' + ''.join(f'{sum(t[c] for t in table.values()):>11}' for c in LOSS_COLUMNS))
    shown = sum((r.get('silent') or {}).get('shown', 0) for r in results)
    chrome = sum((r.get('silent') or {}).get('chrome', 0) for r in results)
    stripped = sum((r.get('silent') or {}).get('shown-stripped', 0) for r in results)
    print(f'not counted above: fully shown {shown} (of them {stripped} only without the output timers, the dump proves the call), pure chrome {chrome}')
    skipped = skipped_by_reason(results)
    measured = sum(1 for r in results if r.get('silent') is not None)
    print(f'silent loss measured on {measured} of {len(results)} recordings, skipped: {dict(skipped) or "none"}')


def self_test():
    """`recount.py --selftest`: the chrome and chunk rules on made-up rows, no recordings."""
    kinds = lambda raw: content_rows(raw)[1:]  # (removed, loose)
    assert content_rows('✢ Nebulizing…')[0] == [] and kinds('✢ Nebulizing…') == (True, False)
    for tail in ('(3s · ↓ 5 tokens)', '(2m 59s · ↓ 12.7k tokens · thought for 2s)', '(running PostToolUse hook · 9m 40s)',
                 '(running PreToolUse hooks… 0/2 · 16s · ↑ 6.9k tokens)', '(1m 5s · ↓ 2.5k tokens · still thinking with medium effort)',
                 '(9s · thinking)', '(Starting some hook...… 1/2 · 17s · ↓ 394 tokens · thinking)'):
        assert kinds('✢ Nebulizing… ' + tail) == (True, False), tail
    # a real row with its own parenthetical is loose: emptied, it is unprobed, never chrome
    assert kinds('● Summary… (3s of work)') == (True, True)
    assert kinds('● Word… (this explains the thing)') == (True, True)
    assert kinds('● Summary… (step one… 1/2)') == (True, True)   # a hook segment alone is no spinner tail
    assert kinds('✻ 503 no healthy upstream · Retrying in 20s · attempt 10/10') == (True, False)
    assert kinds('  ⎿  Initializing…') == (True, False)
    assert kinds('✳ Running SessionStart hooks… (Loading some hook...… 2/3 · 1m 29s · ↑ 6.4k tokens)') == (True, False)
    assert kinds('✢ Crafting… (running PreToolUse hooks… 1/2 · 11s · ↓ 421 tokens · thought for 1s') == (True, False)
    assert kinds('Reading 3 files, running 1 shell command…') == (True, False)
    assert kinds('Running 1 shell command · 8s…') == (True, False)
    assert probes_of('Reading docs/a/mockup-popover.png · 2s\n⎿  mockup-popover.png', 'x') == ['mockup-popover.png']
    assert content_rows('Reading the one-screen README…')[0] == ['Reading the one-screen README…']
    assert content_rows('The Claude Code v2.1 notes say x')[0] == ['The Claude Code v2.1 notes say x']
    body = 'a' * 24 + 'b' * 6
    assert shown_fraction(body, body) == 1.0
    assert shown_fraction('a' * 24 + 'b' * 9, 'a' * 24 + 'zzzzzzzzzzzzzzzzzzzz' + 'a' * 24 + 'b' * 9) == 1.0   # an earlier look-alike
    assert shown_fraction(body, 'a' * 24 + 'zzzzzz') == 0.5
    assert shown_fraction(body, 'a' * 20 + 'b' * 6 + 'qqqq' + 'a' * 24 + 'zzzzzz') == 0.5
    cov = [('call', squeeze('git status --short').lower(), 'turn', '', False),
           ('call', squeeze('cargo test').lower(), 'turn', '', True),
           ('call', squeeze('ls -la').lower(), 'none', 'missing', False),
           ('call', squeeze('ls -la').lower(), 'turn', '', False),
           ('call', squeeze('make all').lower(), 'none', 'folded', True),
           ('call', squeeze('echo hi').lower(), 'none', 'never_drawn', False),
           ('call', squeeze('pwd -P').lower(), 'none', 'before_recording_unproven', False),
           ('call', squeeze('date -u').lower(), 'none', 'before_recording', False),
           ('answer', squeeze('it works').lower(), 'gap', '', False)]
    assert coverage_status(cov, 'call', ['gitstatus--short']) == 'covered'
    assert coverage_status(cov, 'call', ['cargotest']) == 'superseded'
    assert coverage_status(cov, 'call', ['ls-la']) == 'loss'      # one uncovered repeat counts
    assert coverage_status(cov, 'call', ['makeall']) == 'superseded'
    assert coverage_status(cov, 'call', ['echohi']) == 'outside'
    assert coverage_status(cov, 'call', ['pwd-p']) == 'unproven'
    assert coverage_status(cov, 'call', ['date-u']) == 'unproven'
    assert coverage_status(cov, 'call', ['unknown']) is None
    assert coverage_status(cov, 'answer', ['itworks']) == 'covered'
    # prose is no running summary, a count with a known noun is
    assert content_rows('Writing 2 tests for the v2 parser…')[0] == ['Writing 2 tests for the v2 parser…']
    assert kinds('Searching for 2 patterns, reading 1 file…') == (True, False)
    # a lost output row keeps a call partly, only a cut command tail is superseded
    raw = '⏺ Bash(ls -la /tmp/project-dir)\n  ⎿  alpha result line number one here\n     beta result line number two here'
    shown = squeeze('⏺ Bash(ls -la /tmp/project-dir) ⎿ alpha result line number one here')
    assert not command_tail_only(raw, shown)
    assert command_tail_only(raw, squeeze('⏺ Bash(ls -la /tmp/project-dir) ⎿ alpha result line number one here beta result line number two here'))
    raw = '⏺ Bash(cat /tmp/project/app.py)\n  ⎿  import sys and other things here\n     print(the lost output row of the file)'
    assert not command_tail_only(raw, squeeze('⏺ Bash(cat /tmp/project/app.py) ⎿ import sys and other things here'))
    # a cut head is excused by a longer form in the output, once per longer form, with the coverage
    cmd = "cat >> src/sync/runner.rs <<'EOF'"
    head = "⏺ Bash(cat >> src/sync/runner.rs <<'EOF'…)"
    raw = head + '\n  ⎿  wrote the file fine'
    raw2 = head + '\n  ⎿  wrote the other file'
    out = squeeze("⏺ Bash(cat >> src/sync/runner.rs <<'EOF'\nfn a() {}\nEOF) ⎿ wrote the file fine ⎿ wrote the other file")
    covered = [('call', squeeze(cmd + ' fn a() {} EOF').lower(), 'turn', '', False)]
    fresh = lambda: collections.defaultdict(set)
    claimed = fresh()
    assert longer_forms_cover(raw, out, claimed, covered)
    assert not longer_forms_cover(raw2, out, claimed, covered)   # a second call with the same head, one longer form
    assert not longer_forms_cover(raw, out, fresh(), None)       # no coverage dump
    # call A is shown whole, call B with the same head is lost: its line in the dump says missing
    both = covered + [('call', squeeze(cmd + ' fn b() {} EOF').lower(), 'none', 'missing', False)]
    assert not longer_forms_cover(raw, out, fresh(), both)
    unproven = covered + [('call', squeeze(cmd + ' fn c() {} EOF').lower(), 'none', 'before_recording_unproven', False)]
    assert not longer_forms_cover(raw, out, fresh(), unproven)
    assert not longer_forms_cover(raw, squeeze('⏺ Bash(cat >> src/sync/other.rs <<EOF) ⎿ wrote the file fine'), fresh(), covered)
    assert not longer_forms_cover('⏺ Bash(ls…)\n  ⎿  wrote the file fine', squeeze('Bash(ls -la) ⎿ wrote the file fine'), fresh(), covered)
    assert not longer_forms_cover(raw + '\n  ⎿  a lost output row here', out, fresh(), covered)
    # B's lost output row only equals the row of the next call C, which follows B's longer form
    long_b = squeeze("⏺ Bash(cat >> src/sync/runner.rs <<'EOF'\nfn a() {}\nEOF)")
    c_row = squeeze('⎿ other output here ⎿ Finished')
    assert not longer_forms_cover(head + '\n  ⎿  Finished', long_b + c_row, fresh(), covered)
    assert longer_forms_cover(head + '\n  ⎿  Finished', long_b + squeeze('⎿ Finished'), fresh(), covered)   # its own row, adjacent
    # two runs of one command, one missing in the dump, and a longer covered command with the same stem
    runs = covered + [('call', squeeze(cmd + ' fn a() {} EOF').lower(), 'none', 'missing', False),
                      ('call', squeeze(cmd + ' fn a() {} EOF && more').lower(), 'turn', '', False)]
    assert not longer_forms_cover(raw, out, fresh(), runs)
    cut = 'cargo check -q --target x86_64-pc-windows-msvc --… ({}s · {} lines)\n  ⎿  wrote the file fine'
    out2 = squeeze('cargo check -q --target x86_64-pc-windows-msvc --all-features ⎿ wrote the file fine')
    cov2 = [('call', squeeze('cargo check -q --target x86_64-pc-windows-msvc --all-features').lower(), 'turn', '', False)]
    claimed = fresh()
    assert longer_forms_cover(cut.format(85, 3), out2, claimed, cov2)
    assert longer_forms_cover(cut.format(154, 5), out2, claimed, cov2)      # the next tick of the same call
    # the same command run twice, one run shown and one lost: its ticks stay partly
    cov3 = cov2 + [('call', squeeze('cargo check -q --target x86_64-pc-windows-msvc --all-features').lower(), 'none', 'missing', False)]
    claimed = fresh()
    assert not longer_forms_cover(cut.format(12, 1), out2, claimed, cov3)
    assert not longer_forms_cover(cut.format(13, 1), out2, claimed, cov3)
    # a running label: transcript text by the call description, lost when the output does not hold it
    lab = collections.Counter({('run', squeeze('all gates on merged branch')): 1})
    row = 'Running all gates on merged branch\n  ⎿  $ cargo test'
    assert missing_label(row, squeeze('⎿ $ cargo test'), lab)
    assert not missing_label(row, squeeze('Running all gates on merged branch ⎿ $ cargo test'), lab)   # held
    assert not missing_label(row, squeeze('⎿ $ cargo test'), collections.Counter())                  # no description
    assert not missing_label(row.replace('Running', 'Runnings'), squeeze('⎿ $ cargo test'), lab)        # no prefix match
    assert missing_label(row.replace('Running all', 'Writing all'), squeeze('⎿ $ cargo test'), collections.Counter({('write', squeeze('all gates on merged branch')): 1}))
    assert not missing_label(row.replace('Running', 'Walking'), squeeze('⎿ $ cargo test'), lab)
    assert not missing_label(row.replace('merged branch', 'other branch'), squeeze('⎿ $ cargo test'), lab)
    # the timer of a running row is on the output side too, a text that differs only by it is shown
    held = squeeze(drop_timers('Running the gate · 5s\n⎿  $ cargo test --all\n  all green'))
    assert shown_fraction(squeeze(' '.join(content_rows('Running the gate · 3s\n⎿  $ cargo test --all\n  all green')[0])), held) == 1.0
    assert shown_fraction(squeeze(' '.join(content_rows('Running the gate · 3s\n⎿  $ cargo test --all\n  all red')[0])), held) < 1.0
    held = squeeze(drop_timers('User answered:\n⎿  · Build it? → Yes\nRunning 1 shell command…\n⎿  $ ls -la'))
    assert shown_fraction(squeeze(' '.join(content_rows('User answered:\n⎿  · Build it? → Yes\nRunning 1 shell command…\n⎿  $ ls -la')[0])), held) == 1.0
    assert 'Running1shellcommand' not in held and 'Yes' in held
    assert drop_timers('Reading the one-screen README…') == 'Reading the one-screen README…'   # prose stays
    # the same command run twice, run 1 in the output with its timer, run 2 lost: shown only with the dump's proof
    import tempfile
    with tempfile.TemporaryDirectory() as d:
        wr = lambda name, rows: open(os.path.join(d, name), 'w').write('\n'.join(json.dumps(r) for r in rows))
        wr('turns.jsonl', [{'text': 'Running cargo check · 5s\n⎿  $ cargo check --all-targets\n  all ok'}])
        raw = 'Running cargo check · 9s\n⎿  $ cargo check --all-targets\n  all ok'
        wr('unshown.jsonl', [{'rule': 'replaced-animation', 'kind': 'Tool', 'text': raw, 'raw': raw, 'rows': 3, 'times': 1}])
        wr('transcript.jsonl', [])
        run = lambda cov: silent_loss(os.path.join(d, 'unshown.jsonl'), os.path.join(d, 'turns.jsonl'), [os.path.join(d, 'transcript.jsonl')], cov)
        entry = lambda how, reason='': ('call', squeeze('cargo check --all-targets').lower(), how, reason, False)
        assert run([entry('turn'), entry('none', 'missing')]).get('shown', 0) == 0       # run 2 is lost in the dump
        assert run(None).get('shown', 0) == 0                                              # no dump
        assert run([]).get('shown', 0) == 0                                                # no position of the call
        assert run([entry('turn'), entry('gap')]).get('shown-stripped') == 1               # both runs covered
        other = ('call', squeeze('cargo check --all-targets && more').lower(), 'none', 'missing', False)
        assert run([entry('turn'), other]).get('shown', 0) == 0                            # another call with the same text start
        # equal text without any timer: the lost second run is not shown either, the dump says loss
        wr('turns.jsonl', [{'text': 'Running cargo check\n⎿  $ cargo check --all-targets\n  all ok'}])
        assert run([entry('turn'), entry('none', 'missing')]).get('shown', 0) == 0
        assert run([entry('turn'), entry('gap')]).get('shown') == 1
        assert run(None).get('shown', 0) == 0 and run(None).get('replaced-animation/partly') == 1       # no dump: equal text is no proof
        # two calls share their first 30 characters: a row that shows its command whole is tied to the exact one
        def one(raw, turn, cov):
            wr('turns.jsonl', [{'text': turn}])
            wr('unshown.jsonl', [{'rule': 'replaced-animation', 'kind': 'Tool', 'text': raw, 'raw': raw, 'rows': 3, 'times': 1}])
            return run(cov)
        cmd_a = 'cargo check --workspace --all-targets --release --features alpha'
        cmd_b = 'cargo check --workspace --all-targets --release --features beta'
        call = lambda text, how, reason='': ('call', squeeze(text).lower(), how, reason, False)
        shown_a = 'Bash(%s)\n  ⎿  all ok' % cmd_a
        assert one(shown_a, shown_a, [call(cmd_a, 'turn'), call(cmd_b, 'none', 'missing')]).get('shown') == 1   # only the other call is lost
        assert one(shown_a, shown_a, [call(cmd_a, 'turn'), call(cmd_a, 'none', 'missing')]).get('shown', 0) == 0  # identical command, one lost
        cut_a = 'Bash(cargo check --workspace --all-targets --release…)\n  ⎿  all ok\n  ⎿  second line ok'
        tail_a = 'Bash(%s)\n  ⎿  all ok\n  ⎿  second line ok' % cmd_a
        assert one(tail_a, cut_a, [call(cmd_a, 'turn'), call(cmd_b, 'none', 'missing')]).get('replaced-animation/superseded') == 1
        assert one(tail_a, cut_a, [call(cmd_a, 'turn'), call(cmd_a, 'none', 'missing')]).get('replaced-animation/superseded', 0) == 0
        assert one(tail_a, cut_a, [call(cmd_a, 'none', 'before_recording_unproven')]).get('replaced-animation/superseded', 0) == 0   # unproven is possible loss
        assert one(tail_a, cut_a, None).get('replaced-animation/superseded', 0) == 0                      # no dump: partly
        # the same for a whole `⎿ $ cmd` row
        dollar = '⎿  $ %s\n  all ok' % cmd_a
        assert one(dollar, dollar, [call(cmd_a, 'turn'), call(cmd_b, 'none', 'missing')]).get('shown') == 1
        assert one(dollar, dollar, [call(cmd_a, 'turn'), call(cmd_a, 'none', 'missing')]).get('shown', 0) == 0
        assert one(dollar, dollar, [call(cmd_a, 'turn'), call(cmd_a + ' && echo more', 'none', 'missing')]).get('shown', 0) == 0   # a wrapped longer command
        assert one(shown_a, shown_a, [call(cmd_a, 'turn'), call(cmd_a, 'none', 'before_recording_unproven')]).get('shown', 0) == 0
        # a wrapped `⎿ $` command: the first row is only a prefix, so every call that starts with it stays a candidate
        wrapped = '⎿  $ cargo check --workspace --all-targets --release --fea\n  tures alpha\n  all ok'
        assert one(wrapped, wrapped, [call(cmd_a, 'turn')]).get('shown') == 1
        assert one(wrapped, wrapped, [call(cmd_a, 'turn'), call(cmd_b, 'none', 'missing')]).get('shown', 0) == 0   # coarse, only over-counts
        assert one(wrapped, wrapped, [call(cmd_a, 'turn'), call(cmd_a, 'none', 'missing')]).get('shown', 0) == 0
        # the same for an answer and a prompt: identical text twice, one run lost
        for role, kind in (('Assistant', 'answer'), ('User', 'prompt')):
            said = 'the build is green and the new tests pass on every platform'
            wr('turns.jsonl', [{'text': said}])
            wr('unshown.jsonl', [{'rule': 'replaced-animation', 'kind': role, 'text': said, 'raw': said, 'rows': 1, 'times': 1}])
            line = lambda how, reason='': (kind, squeeze(said).lower(), how, reason, False)
            assert run([line('turn'), line('none', 'missing')]).get('shown', 0) == 0
            assert run([line('turn'), line('gap')]).get('shown') == 1
            assert run(None).get('shown', 0) == 0
            assert run([line('turn'), line('none', 'before_recording_unproven')]).get('shown', 0) == 0   # unproven is possible loss
            assert run([line('turn'), line('none', 'after_recording')]).get('shown') == 1                 # the screen cannot show it
    runs = [{'silent_skipped': 'transcript-gone'}, {'silent_skipped': 'no-coverage'}, {'silent_skipped': 'transcript-gone'}, {'silent': {}}]
    assert skipped_by_reason(runs) == collections.Counter({'transcript-gone': 2, 'no-coverage': 1})
    assert not skipped_by_reason([{'silent': {}}])
    print('selftest ok')


if __name__ == '__main__':
    self_test()
