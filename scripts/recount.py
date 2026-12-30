#!/usr/bin/env python3
"""Archive re-count of `agr transcript --check` (ADR 8, decision 42).

Usage: scripts/recount.py AGR_BINARY --pairs pairs.json [--extra extra.json] [--out run.json] [--jobs 1] [--coverage] [--compare old.json]

pairs.json is a list of [recording file name, [size, transcript path, by_id]], it holds local paths
and stays outside the repo. Every recording is checked against its session chain: the paired
transcript plus every other transcript of the same project folder that has 3 or more messages
inside the recording's wall clock window, ordered by first timestamp. Prints the per-class
table (reason, role) and the totals, `--compare` adds the column of an earlier run.
"""
import argparse, collections, concurrent.futures as cf, gzip, json, os, re, shutil, subprocess, sys, tempfile, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops the script folder
import gate_listing
from loss_gauge import has_unshown_flag, print_loss, self_test, silent_loss, skipped_by_reason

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


def cast_start(path):
    """The start time of the cast header, None when the header has none (header_window takes 0 for the chain window)."""
    op = gzip.open if path.endswith('.gz') else open
    with op(path, 'rt', errors='replace') as fh:
        return json.loads(fh.readline()).get('timestamp')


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
    out. Ordered by last timestamp (a resumed session's history is drawn before what came after it)."""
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
    return sorted(members, key=lambda p: times[p][-1])


def run_one(agr, name, paired, loss=False, coverage=False, proof=((), None)):
    files = chain(agr, name, paired[1])
    cut = gate_listing.boundary_of(name) is not None
    scratch = tempfile.mkdtemp(prefix='recount-') if loss or cut else None   # a cut recording needs its turns to derive the cut
    try:
        out_path = os.path.join(scratch, 'turns.jsonl') if scratch else '/dev/null'
        unshown_path = os.path.join(scratch, 'unshown.jsonl') if loss else None
        cmd = [agr, 'transcript', REC + name, '-o', out_path]
        if loss:
            cmd += ['--debug-unshown', unshown_path]
        for f in files:
            cmd += ['--check', f]
        t0 = time.time()
        timed_out = False
        env = dict(os.environ)
        cover_path = os.path.join(scratch, 'coverage.jsonl') if loss else None   # the gauge always needs the dump
        drops_path = os.path.join(scratch, 'drops.jsonl') if loss else None
        if cover_path:
            env['AGR_CHECK_COVERAGE'] = cover_path
            env['AGR_UNSHOWN_DROPS'] = drops_path
        try:
            out = subprocess.run(cmd, capture_output=True, text=True, errors='replace', timeout=600, env=env).stderr
        except subprocess.TimeoutExpired:
            out, timed_out = 'TIMEOUT', True
        silent, skipped, gauge_rows = None, None, []
        cut_info = {}
        if cut:   # Q17: the cut seq of this conversion, from its own boundary row, fails loud when it is not there exactly once
            try:
                seq, time_, anchor, header = gate_listing.derive_cut(name, gate_listing.read_turns(out_path), *proof, cast_start(REC + name))
            except OSError as e:
                raise gate_listing.CutError(f'{name}: no output to derive the cut from ({e})')
            b = gate_listing.boundary_of(name)
            turns = gate_listing.read_turns(out_path)
            rows_before = collections.Counter(t.get('role') for t in turns if t.get('time') is not None and t['time'] < time_)   # by time alone
            cut_info = dict(cut_seq=seq, cut_time=time_, rows_before_cut=dict(rows_before), cut_proof=dict(role=b['role'], digest=b['digest'], time=anchor, seq=seq, span=proof[1][0][0][0] - proof[1][1], header=header))   # span: first typed prompt stamp minus earliest stamp
            cut_info['session_start'], cut_info['session_start_diff'] = gate_listing.session_start(name, out.splitlines(), time_)   # P1d: the check filters on this start
        if loss:
            if timed_out:
                skipped = 'timeout'
            else:
                try:
                    if not os.path.exists(cover_path):
                        skipped = 'no-coverage'   # a binary without AGR_CHECK_COVERAGE or a crash: no silent-loss run on equal text alone
                    else:
                        gauge_rows = []
                        if not os.path.exists(drops_path):
                            raise gate_listing.GaugeStop(f'{name}: no AGR_UNSHOWN_DROPS file, the binary is older than PLAN 0b-1')
                        drops = gate_listing.read_drops(drops_path)
                        silent = silent_loss(unshown_path, out_path, gauge_rows, drops, gate_listing.read_whole(drops_path))
                        gauge_rows += gate_listing.ledger_rows(name, drops_path, gate_listing.timeline(out_path))
                        if cut:   # P1c: the credits of a cut recording are checked against the cut, digest only, no text kept
                            cut_info['coverage'] = gate_listing.read_coverage(cover_path, gate_listing.timeline(out_path))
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
        end=next((l for l in lines if l.startswith('recording end:')), None),   # TRUE END: the end the check used and the hold that set it
        lossy=[l for l in lines if l.startswith(('rows not kept:', 'replaced rows by fate:', 'missing left out:'))],
        problems=problem_lines(lines),
        refused=gate_listing.parse_refused(lines),
        moved=gate_listing.parse_moved(lines),
        sessions=[l for l in lines if gate_listing.is_session_line(l)],
        listing=gate_listing.check_rows(name, lines) + [dict(x, rec=name) for x in gauge_rows],
        **cut_info,
    )


def problem_lines(lines):
    """The stderr lines of a check run that are no known line: wrong turns, duplicates, missing items."""
    known = ('check:', 'refused ', 'moved pairings ', 'rows not kept:', 'replaced rows by fate:', 'missing left out:', 'recording end:')
    return [l for l in lines if not l.startswith(known) and not gate_listing.is_listing_line(l) and not gate_listing.is_session_line(l) and 'versions:' not in l[:12]]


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
    num = lambda r, k: int(m[1]) if (m := re.search(r'(?<![\w-])' + k + r' (\d+)', r['line'])) else 0
    # held-before-session: credits held before their session (P1c), beside missing, not 0 is not finished.
    # unchecked-kind-before-session: an upper bound of credited kinds outside the coverage dump held before the cut.
    out = {k: sum(num(r, k) for r in results) for k in ('wrong', 'duplicates', 'missing', 'held-before-session')}
    unchecked = sum(v for r in results for v in (r.get('unchecked') or {}).values() if v)   # printed only when a cut recording bounds above 0
    # TRUE END: items and running rows past one end but not proven after, and holds past the file end, count against the finish line, printed when above 0
    for k in ('after-recording-unproven', 'stale-running-unproven', 'held-after-file-end'):
        if (n := sum(num(r, k) for r in results)):
            out[k] = n
    # A duplicate that moves into the listing counter nets 0 here and credits nothing (O1a), printed when above 0.
    if (n := sum(num(r, 'gap-copies-no-turn') for r in results)):
        out['gap-copies-no-turn'] = n
        out['duplicates + gap-copies-no-turn'] = out['duplicates'] + n
    return dict(out, **{'unchecked-kind-before-session': unchecked}) if unchecked else out


def _totals_selftest():
    t = totals([dict(line='check: wrong 1 duplicates 3 missing 0 gap-copies-no-turn 2 continued-repeat 0')])
    assert (t['duplicates'], t['gap-copies-no-turn'], t['duplicates + gap-copies-no-turn']) == (3, 2, 5), t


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


def lower_priority(nice=os.nice):
    """Run at the lowest priority so the machine stays usable. A process that may not raise its niceness (cargo test under nice 19) keeps its own."""
    try:
        nice(19)
    except OSError:
        pass


def _nice_selftest():
    # a process that may not raise its niceness (cargo test under nice 19) must still run the script
    def refuse(n):
        raise PermissionError(1, 'Operation not permitted')
    lower_priority(refuse)
    seen = []
    lower_priority(seen.append)
    assert seen == [19], seen
    # a gate run without --expect is a usage error (exit 2), never a pass on whatever was counted
    r = subprocess.run([sys.executable, '-I', os.path.abspath(__file__), '/bin/false', '--pairs', '/dev/null'], capture_output=True, text=True)
    assert r.returncode == 2 and '--expect' in r.stderr, (r.returncode, r.stderr[-200:])
    # the credits held before their session are summed beside missing, a finish line with them above 0 is not reached
    got = totals([dict(line='check: wrong 0 duplicates 0 missing 2 held-before-session 3'), dict(line='check: wrong 1 duplicates 0 missing 0')])
    assert got == {'wrong': 1, 'duplicates': 0, 'missing': 2, 'held-before-session': 3}, got
    got = totals([dict(line='check: wrong 0 duplicates 0 missing 0', unchecked={'thinking': None, 'notice': 3, 'result': None}), dict(line='check: wrong 0')])
    assert got['unchecked-kind-before-session'] == 3, got   # an upper bound, it counts against the finish line
    got = totals([dict(line='check: wrong 0 duplicates 0 x-missing 5 missing 1')])   # a counter ending in another's name is not summed into it
    assert got['missing'] == 1, got
    # P1d part 2: the refused line is a known line, never a problem
    got = problem_lines(['check: wrong 0', 'refused before-session 2', 'listed: refused-before-session: call x [not held] [after seq 1, time 1.000]', 'no match: Tool y [seq 3, time 2.000]'])
    assert got == ['no match: Tool y [seq 3, time 2.000]'], got
    # P1d after-end half: the moved pairings line is a known line too
    got = problem_lines(['check: wrong 0', 'refused before-session 0 after-recording 1', 'moved pairings 1', 'no match: Tool y [seq 3, time 2.000]'])
    assert got == ['no match: Tool y [seq 3, time 2.000]'], got
    got = totals([dict(line='check: wrong 0 duplicates 0 missing 1 after-recording-unproven 4 stale-running-unproven 1 held-after-file-end 2 end-contradiction 1'), dict(line='check: missing 0 after-recording-unproven 0')])
    assert got == {'wrong': 0, 'duplicates': 0, 'missing': 1, 'held-before-session': 0, 'after-recording-unproven': 4, 'stale-running-unproven': 1, 'held-after-file-end': 2}, got
    # a cast header without a start time gives no start, never 0: the Q17 cut then fails loud instead of taking one place alone
    import tempfile
    with tempfile.TemporaryDirectory() as d:
        for head, want in (({'version': 2}, None), ({'version': 2, 'timestamp': 1762353101}, 1762353101)):
            path = os.path.join(d, 'r.cast')
            with open(path, 'w') as fh:
                fh.write(json.dumps(head) + '\n[0.5, "o", "x"]\n')
            assert cast_start(path) == want, (head, cast_start(path))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('agr', nargs='?')
    ap.add_argument('--pairs', help='pair list, kept outside the repo (it holds local paths)')
    ap.add_argument('--extra', help='JSON object: recording name prefix -> session ids the chain rules do not find')
    ap.add_argument('--out', default='/tmp/recount.json')
    ap.add_argument('--jobs', type=int, default=1, help='recordings at once, the default is one so the machine stays usable')
    ap.add_argument('--expect', type=int, help='the number of recordings that must give a check line, fewer is GATE VOID (exit 3), use it in every gate command')
    ap.add_argument('--skip', default='', help='comma list of name parts of the known skipped recordings (a transcript gone): one without a check line that is not named, or a named one with a check line, is GATE VOID')
    ap.add_argument('--compare')
    ap.add_argument('--history', help='the frozen copy of the prompt log (history.jsonl) the Q17 anchor is proven on, kept outside the repo')
    ap.add_argument('--transcript', help='the frozen copy of the transcript the Q17 anchor is proven on, kept outside the repo')
    ap.add_argument('--selftest', action='store_true')
    ap.add_argument('--coverage', action='store_true', help='kept for old command lines, the coverage dump is always used (binary with AGR_CHECK_COVERAGE)')
    a = ap.parse_args()
    if not a.selftest and a.expect is None:
        ap.error('--expect N is required: the number of recordings that must give a check line (33 for the paired set)')
    lower_priority()
    if a.selftest:
        _nice_selftest()
        _totals_selftest()
        return self_test()
    if not (a.agr and a.pairs):
        ap.error('the binary and --pairs are required')
    if a.extra:
        EXTRA.update(json.load(open(a.extra, errors='replace')))
    pairs = [(n, b) for n, b in json.load(open(a.pairs, errors='replace')) if b]
    # Claude Code removes old transcripts: a pair whose transcript is gone cannot be checked.
    gone = [n for n, b in pairs if not os.path.exists(b[1])]
    pairs = [(n, b) for n, b in pairs if os.path.exists(b[1])]
    with cf.ThreadPoolExecutor(a.jobs) as pool:
        loss = has_unshown_flag(a.agr)
        try:
            proof = ((), None)
            if any(gate_listing.boundary_of(n) for n, _ in pairs):
                if not (a.history and a.transcript):
                    raise gate_listing.CutError('a cut recording is in the pairs, --history and --transcript (the frozen copies) are required')
                proof = (gate_listing.read_history(a.history), gate_listing.read_transcript(a.transcript))
            results = list(pool.map(lambda p: run_one(a.agr, *p, loss=loss, coverage=a.coverage, proof=proof), pairs))
        except gate_listing.CutError as e:
            print(f'CUT FAILED: {e}', file=sys.stderr)
            sys.exit(2)
    # a pair without its transcript is a result of its own, so the saved run and --compare show why a total fell
    results += [dict(name=n, chain=[], silent=None, silent_skipped='transcript-gone', secs=0, line='skipped: transcript gone', lossy=[], problems=[]) for n in gone]
    gate_listing.apply_cut(results)   # Q17: a recording with no transcript for its early part counts from the cut on
    for r in results:
        if r.get('cut_seq') is not None:
            print(f'cut seq {r["cut_seq"]} cut time {r["cut_time"]:.3f} anchor seq {r["cut_proof"]["seq"]} anchor time {r["cut_proof"]["time"]}: '
                  f'{r.get("cut", 0)} check rows cut (no transcript, gauge rows are never cut), '
                  f'{r.get("window_redraw", 0)} scrollback-redraw rows left out of the window test, check session start {r["session_start"]:.3f} '
                  f'({r["session_start_diff"]:+.3f} s from the cut): {r["name"]}', file=sys.stderr)
            print(f'unchecked kinds held before the cut (upper bounds, cause group unchecked-kind-before-session): '
                  + ', '.join(f'{k} ' + ('n/a (in no count)' if v is None else f'at most {v}') for k, v in r.get('unchecked', {}).items()) + f': {r["name"]}', file=sys.stderr)
    json.dump(results, open(a.out, 'w'), indent=1)
    gate_listing.write(results, os.path.splitext(a.out)[0] + '.listing.jsonl')
    new = classes(results)
    old = classes(json.load(open(a.compare, errors='replace'))) if a.compare else None
    print(f'{"class":32} {"now":>6}' + (f' {"before":>7}' if old else ''))
    for k in sorted(new.keys() | (old.keys() if old else set()), key=lambda k: (-new[k], k)):   # ties by name, so every .out is reproducible
        print(f'{" ".join(k):32} {new[k]:>6}' + (f' {old[k]:>7}' if old else ''))
    print({k: sum(int(m[1]) for r in results if (m := re.search(r'(?<![\w-])' + k + r' (\d+)', r['line']))) for k in ('earlier-version-gaps', 'scrollback-redraw', 'queued-preview-gaps')})
    print(totals(results), 'shown-nowhere rows:', dict(lossy_totals(results)))
    out = collections.Counter()
    for r in results:
        for l in r['lossy']:
            if l.startswith('missing left out:'):
                for m in re.finditer(r'([a-z-]+) (\d+)', l[len('missing left out:'):]):
                    out[m[1]] += int(m[2])
    print('missing left out, per reason:', dict(out))
    print('replaced rows by fate (distinct texts):', dict(fate_totals(results)))
    if loss:
        print_loss(results)
    else:
        print('silent loss: not measured, the binary has no --debug-unshown')
    now_skipped = skipped_by_reason(results)
    before = skipped_by_reason(json.load(open(a.compare, errors='replace'))) if a.compare else None
    print('skipped recordings, by reason:', dict(now_skipped) or 'none', *(['before:', dict(before) or 'none'] if before is not None else []))
    print('chains of more than one file:', sum(len(r['chain']) > 1 for r in results), 'of', len(results))
    broken = gate_listing.verify(results)   # after every print, so the table output stays as it was
    for name, (rows, tied) in gate_listing.ties(results).items():
        print(f'listing: {name} rows {rows} tie {tied}', file=sys.stderr)
    for problem in broken:
        print('LISTING MISMATCH:', problem, file=sys.stderr)
    if gate_listing.void_results(results, a.expect, [k for k in a.skip.split(',') if k and k != '-']):
        print(gate_listing.void_results(results, a.expect, [k for k in a.skip.split(',') if k and k != '-']), file=sys.stderr)
        sys.exit(3)
    sys.exit(1 if broken else 0)


main()
