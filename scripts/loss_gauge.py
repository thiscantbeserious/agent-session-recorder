#!/usr/bin/env python3
"""The silent-loss gauge of `scripts/recount.py`: which texts a drop rule kept out of the turns and
gaps, by what the converter says its own block holds (PLAN R.3 0b-1). The output, the transcript and
the coverage dump are never searched, the gauge only moves a drop down, never up.

Needs a binary whose `--debug-unshown` and AGR_UNSHOWN_DROPS lines carry `held`, a line without it
stops the gauge (`GaugeStop`). The texts are read at run time only, nothing is stored.
`python3 -I scripts/loss_gauge.py` runs the self-test on made-up rows, no recordings.
"""
import collections, json, os, re, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops the script folder
import gate_listing
from gate_listing import GaugeStop

LOSS_CLASSES = ('call', 'answer', 'prompt', 'teammate', 'other')
LOSS_COLUMNS = LOSS_CLASSES + ('partly', 'verdict-mismatch')


def has_unshown_flag(agr):
    help_text = subprocess.run([agr, 'transcript', '--help'], capture_output=True, text=True).stdout
    return '--debug-unshown' in help_text


def read_lines(path):
    with open(path, errors='replace') as fh:
        yield from fh


def loss_class(row):
    if re.match(r'^(Teammate @|Another Claude session|› Message from @)', row['text']):
        return 'teammate'
    return {'Tool': 'call', 'Assistant': 'answer', 'User': 'prompt'}.get(row.get('kind'), 'other')


def rows_of(text):
    """The rows of a text that count, as the converter cuts them (ledger `drop_rows_of`): trimmed, no blank row."""
    return [r.strip() for r in text.split('\n') if r.strip()]


def row_run(want, have):
    """`want` stands in `have` as whole, equal, consecutive rows (the converter's row-run rule)."""
    return bool(want) and any(have[i:i + len(want)] == want for i in range(len(have) - len(want) + 1))


def silent_loss(unshown_path, out_path, listing=None, drops=None, whole=()):
    """Per drop rule and column, the listed drops of the binary, one count per run line. The column
    comes from `held` alone (PLAN 0b-1 3.1): `partly` is the partly column, `none` the loss column of
    the drop's class. Only a drop the converter's fate calls `chrome:<rule>` is `chrome`, a row that
    looks like chrome keeps its loss column. `whole` holds the drops the binary held whole, (rule, text,
    holder seq, ms, rows as drawn): each is tested against its holder entry in turns.jsonl by the
    converter's row-run rule and moves down to `verdict-mismatch` when it fails (3.4). `listing`, when given, takes one row per drop
    (gate_listing.py), `drops` maps (rule, text) to drop times for a line without its own."""
    entries = gate_listing.timeline(out_path) if (drops or whole) else []
    counts = collections.Counter()

    def bump(key, row):
        counts[key] += 1
        if listing is not None:
            at = row.get('drops_at') or (drops or {}).get((row['rule'], row['text'])) or [None]
            for i, ms in enumerate(at):
                seqs = gate_listing.place(entries, ms) if ms is not None else []
                listing.append(dict(source='gauge', rule=row['rule'], column=key, digest=gate_listing.digest(row['text']),
                                    head=' '.join(row['text'].split())[:60], counted=i == 0, rows=row.get('rows'),
                                    times=row.get('times'), seq=seqs[0] if len(seqs) == 1 else None, seqs=seqs,
                                    tie=len(seqs) > 1, after=ms is not None, time=None if ms is None else ms / 1000))

    for line in read_lines(unshown_path):
        if not line.strip():
            continue
        row = json.loads(line)
        if 'held' not in row:
            raise GaugeStop('%s: a drop line without held, the binary is older than PLAN 0b-1' % unshown_path)
        if (row.get('fate') or '').startswith('chrome:'):
            bump('chrome', row)
        elif row['held'] == 'partly':
            bump(row['rule'] + '/partly', row)
        else:
            bump(row['rule'] + '/' + loss_class(row), row)
    if whole:
        texts = {json.loads(l)['seq']: json.loads(l).get('text') or '' for l in read_lines(out_path) if l.strip()}
        for rule, text, seq, ms, raw in whole:
            if not row_run(rows_of(raw), rows_of(texts.get(seq, ''))):
                bump(rule + '/verdict-mismatch', dict(rule=rule, text=text, drops_at=[ms], rows=None, times=1))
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
    print('silent loss, listed drop runs their own block does not hold whole, per drop rule:')
    print(f'{"rule":24}' + ''.join(f'{c:>11}' for c in LOSS_COLUMNS))
    for rule in sorted(table):
        print(f'{rule:24}' + ''.join(f'{table[rule][c]:>11}' for c in LOSS_COLUMNS))
    print(f'{"all":24}' + ''.join(f'{sum(t[c] for t in table.values()):>11}' for c in LOSS_COLUMNS))
    chrome = sum((r.get('silent') or {}).get('chrome', 0) for r in results)
    print(f'not counted above: pure chrome {chrome}')
    skipped = skipped_by_reason(results)
    measured = sum(1 for r in results if r.get('silent') is not None)
    print(f'silent loss measured on {measured} of {len(results)} recordings, skipped: {dict(skipped) or "none"}')


def self_test():
    """`recount.py --selftest`: the chrome and chunk rules on made-up rows, no recordings."""
    import tempfile
    # drop holders (PLAN 0b-1 3.1 to 3.4): the column comes from `held` alone, the output and the dump are
    # never searched, a whole drop is only ever moved down
    with tempfile.TemporaryDirectory() as d:
        wr = lambda name, rows: open(os.path.join(d, name), 'w').write('\n'.join(json.dumps(r) for r in rows))
        said = 'the build is green and the new tests pass on every platform'
        wr('turns.jsonl', [{'text': said, 'time': 1.0, 'seq': 0}, {'text': 'later', 'time': 2.0, 'seq': 1}])
        def run(rows, listing=None, drops=None, whole=None):
            wr('unshown.jsonl', rows)
            return silent_loss(os.path.join(d, 'unshown.jsonl'), os.path.join(d, 'turns.jsonl'), listing=listing, drops=drops, whole=whole)
        base = {'rule': 'strip-held', 'kind': 'Assistant', 'text': said, 'raw': said, 'rows': 1, 'times': 1, 'drops_at': [1000]}
        # (o) a line without `held` stops the gauge, there is no whole-output path
        try:
            run([base])
            raise AssertionError('a drop line without held must stop the gauge')
        except GaugeStop:
            pass
        none = dict(base, held='none', owner=None, owner_seq=None)
        # (e), (s) equal text in another entry is no cover and no probe runs: the loss column of the class
        assert run([none]) == {'strip-held/answer': 1}, run([none])
        assert run([dict(none, kind='Tool')]) == {'strip-held/call': 1}
        assert run([dict(none, text='x y', raw='x y')]) == {'strip-held/answer': 1}   # not in any transcript: still the class
        # the chrome bucket takes only what the converter's fate calls chrome (`chrome:<rule>`), a row that
        # looks like chrome keeps the loss column of its kind
        assert run([dict(none, text='⏺ Done…', raw='⏺ Done…')]) == {'strip-held/answer': 1}
        assert run([dict(none, kind='Unknown', text='✢ Nebulizing…', raw='✢ Nebulizing…')]) == {'strip-held/other': 1}
        assert run([dict(none, kind='Unknown', text='● Summary… (3s of work)', raw='● Summary… (3s of work)')]) == {'strip-held/other': 1}
        assert run([dict(none, kind='Unknown', fate='chrome:spinner', text='✢ Nebulizing…', raw='✢ Nebulizing…')]) == {'chrome': 1}
        assert run([dict(none, kind='Unknown', fate='uncategorised', text='✢ Nebulizing…', raw='✢ Nebulizing…')]) == {'strip-held/other': 1}
        assert run([dict(base, held='partly', owner=4, owner_seq=0)]) == {'strip-held/partly': 1}     # some rows held: partly, never shown
        # one count per run line, a drop with no owner is a run of its own
        two = run([dict(base, held='partly', owner=4, owner_seq=0), dict(base, held='partly', owner=5, owner_seq=0)])
        assert two == {'strip-held/partly': 2}, two
        twice = run([dict(none, drops_at=[1000]), dict(none, drops_at=[1000])])
        assert sum(twice.values()) == 2, twice
        same = run([dict(base, held='partly', owner=4, owner_seq=0, times=2, drops_at=[1000, 2000])])
        assert same == {'strip-held/partly': 1}, same
        # T, U, T (blocker u): the binary writes one line per run, two runs of one text by one block count
        # twice, also when both runs start at the same page time
        tut = run([dict(base, held='partly', owner=4, owner_seq=0, drops_at=[1000]), dict(base, held='partly', owner=4, owner_seq=0, drops_at=[1000])])
        assert tut == {'strip-held/partly': 2}, tut
        # the listing holds one row per drop with the seq its time maps to, only the first row of a run is counted
        lst = []
        got = run([dict(none, times=3, drops_at=[500, 1500, 2500])], lst, {('strip-held', said): [500, 1500, 2500]})
        assert [(x['seq'], x['counted']) for x in lst] == [(None, True), (0, False), (1, False)], lst
        assert collections.Counter(x['column'] for x in lst if x['counted']) == collections.Counter(got), (lst, got)
        # (p) a drop the binary holds whole is tested against its holder entry by the converter's row-run rule:
        # its trimmed non-blank rows stand as whole, equal, consecutive rows of the entry. A drop that fails
        # moves down to verdict-mismatch, a passing one counts nothing
        wr('turns.jsonl', [{'text': said, 'time': 1.0, 'seq': 0}, {'text': 'later', 'time': 2.0, 'seq': 1},
                           {'text': 'xab\ncdy', 'time': 3.0, 'seq': 2}, {'text': 'top\n  ab\n  cd  \n\nend', 'time': 4.0, 'seq': 3}])
        lst = []
        whole = [('replaced-animation', said, 0, 1000, said), ('replaced-animation', 'build is green', 0, 1000, 'build is green'),
                 ('replaced-animation', 'later', 0, 1000, 'later'), ('replaced-animation', 'later', 1, 2000, 'later'),
                 ('replaced-animation', 'x', 7, 1000, 'x'), ('replaced-animation', 'ab cd', 2, 3000, 'ab\ncd'),
                 ('replaced-animation', 'ab cd', 3, 4000, 'ab\n cd'), ('replaced-animation', 'cd end', 3, 4000, 'cd\nend')]
        got = run([], lst, whole=whole)
        assert got == {'replaced-animation/verdict-mismatch': 4}, got
        assert collections.Counter(x['column'] for x in lst if x['counted']) == collections.Counter(got), lst
    runs = [{'silent_skipped': 'transcript-gone'}, {'silent_skipped': 'no-coverage'}, {'silent_skipped': 'transcript-gone'}, {'silent': {}}]
    assert skipped_by_reason(runs) == collections.Counter({'transcript-gone': 2, 'no-coverage': 1})
    assert not skipped_by_reason([{'silent': {}}])
    print('selftest ok (listing)')


if __name__ == '__main__':
    self_test()
