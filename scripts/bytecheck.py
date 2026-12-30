#!/usr/bin/env python3
"""Byte check of two agr binaries over the recordings of a pairs file.

Usage: scripts/bytecheck.py BASE_BIN NEW_BIN PAIRS OUTDIR EXPECT SKIP
Every recording is converted by both binaries (with and without AGR_UNSHOWN_DROPS), the turns file, the
unshown file and the drops file are compared by hash, each side writes its own files into OUTDIR.
SKIP is a comma list of name parts of the casts known to write no turns file, or '-' for none: a cast without a
turns file that is not named, or a named one that wrote one, is VOID. EXPECT is required, the number of recordings that must write a turns file with BOTH binaries (51 for the full set):
fewer is BYTECHECK VOID (exit 3), the missing recordings are listed. A run that wrote no file at all is
VOID too, never an EQUAL. Exit 1 on a difference, 3 on VOID, 0 otherwise.
Recordings are read from AGR_BYTECHECK_REC, default ~/recorded_agent_sessions/claude/.
"""
import concurrent.futures as cf, glob, hashlib, json, os, subprocess, sys, tempfile


def digest(path):
    return hashlib.sha256(open(path, 'rb').read()).hexdigest() if os.path.exists(path) else 'ABSENT'


def run(binary, rec, outdir, tag, i, mode):
    base = f'{outdir}/{i:02d}-{tag}-{mode}'
    files = [base + '.turns', base + '.unshown', base + '.drops']
    for f in files:
        if os.path.exists(f):
            os.remove(f)
    env = dict(os.environ)
    env.pop('AGR_UNSHOWN_DROPS', None)
    env.pop('AGR_CHECK_COVERAGE', None)
    if mode == 'set':
        env['AGR_UNSHOWN_DROPS'] = files[2]
        env['AGR_CHECK_COVERAGE'] = files[2] + '.cov'
    r = subprocess.run([binary, 'transcript', rec, '-o', files[0], '--debug-unshown', files[1]],
                       capture_output=True, env=env, timeout=900)
    out = r.returncode, [digest(f) for f in files]
    for f in glob.glob(glob.escape(files[2]) + '.cov*'):   # coverage side files (.cov, .cov.entries) are not compared, do not leave them behind
        os.remove(f)
    return out


def check(base_bin, new_bin, pairs, outdir, rec_dir=None):
    """(report lines, exit code)"""
    rec_dir = rec_dir or os.environ.get('AGR_BYTECHECK_REC') or os.path.expanduser('~/recorded_agent_sessions/claude/')
    data = json.load(open(pairs))
    os.makedirs(outdir, exist_ok=True)

    def job(item):
        i, (name, paired) = item
        rec = rec_dir + name
        return i, name, bool(paired), {mode: (run(base_bin, rec, outdir, 'a', i, mode), run(new_bin, rec, outdir, 'b', i, mode))
                                      for mode in ('unset', 'set')}
    lines, bad, both = [], 0, []
    with cf.ThreadPoolExecutor(3) as ex:
        for i, name, paired, res in ex.map(job, enumerate(data)):
            for mode, (a, b) in res.items():
                ok = a[0] == b[0] and a[1] == b[1]
                nofile = a[1][0] == 'ABSENT' and b[1][0] == 'ABSENT'   # two failed runs are no EQUAL
                bad += not ok or nofile
                lines.append(f"{'paired' if paired else 'unpaired'}\t{name}\tAGR_UNSHOWN_DROPS={mode}\t{'NOFILE' if nofile else 'EQUAL' if ok else 'DIFF'}"
                             f"\trc={a[0]}/{b[0]}\tturns={a[1][0][:8]}/{b[1][0][:8]}")
                if mode == 'unset' and 'ABSENT' not in (a[1][0], b[1][0]):
                    both.append(name)
    lines.append(f'casts with a turns file from both binaries: {len(both)} of {len(data)}')
    return lines, bad, both, data


def main(argv):
    expect = int(argv[4]) if len(argv) > 4 else None   # the command line requires it, the self-test calls without
    skip = [k for k in (argv[5] if len(argv) > 5 else '-').split(',') if k and k != '-']
    lines, bad, both, data = check(*argv[:4])
    print('\n'.join(lines))
    names = [n for n, _ in data]
    unnamed = sorted(n for n in names if n not in both and not any(k in n for k in skip))
    gave = sorted(n for n in both if any(k in n for k in skip))
    if not both or (expect is not None and len(both) < expect) or unnamed or gave:
        print(f'BYTECHECK VOID: {len(both)} casts wrote turns with both binaries, {expect if expect is not None else 1} expected, '
              f'no turns file and not a named skip: {unnamed}, named skip that wrote one: {gave}')
        return 3
    print(f'TOTAL casts={len(data)} diffs={bad}')
    return 1 if bad else 0


def self_test():
    """Fake binaries in a temp dir: equal output, a difference, a binary that writes nothing."""
    here = set(os.listdir('.'))
    with tempfile.TemporaryDirectory() as d:
        def fake(name, body):
            p = f'{d}/{name}'
            open(p, 'w').write('#!/bin/sh\n' + body)
            os.chmod(p, 0o755)
            return p
        # args: transcript REC -o TURNS --debug-unshown UNSHOWN
        same = fake('same', 'echo one > "$4"; echo u > "$6"\n')
        other = fake('other', 'echo two > "$4"; echo u > "$6"\n')
        nothing = fake('nothing', 'exit 1\n')
        covw = fake('covw', 'echo one > "$4"; echo u > "$6"; if [ -n "$AGR_CHECK_COVERAGE" ]; then echo c > "$AGR_CHECK_COVERAGE"; echo e > "$AGR_CHECK_COVERAGE.entries"; fi\n')
        pairs = f'{d}/pairs.json'
        json.dump([['a.cast', None], ['b.cast', None]], open(pairs, 'w'))
        lines, bad, both, _ = check(same, same, pairs, f'{d}/o1', rec_dir=d + '/')
        assert bad == 0 and len(both) == 2, (bad, both)
        assert main([same, same, pairs, f'{d}/o5', '2', '-']) == 0 and main([same, other, pairs, f'{d}/o6', '2', '-']) == 1
        assert main([same, same, pairs, f'{d}/o8', '2', 'b.cast']) == 3, 'a named skip that wrote a turns file is VOID'
        assert main([same, same, pairs, f'{d}/o7', '3', '-']) == 3, 'fewer casts than expected is VOID'
        check(covw, covw, pairs, f'{d}/o9', rec_dir=d + '/')
        assert not glob.glob(f'{d}/o9/*.cov*'), 'coverage side files are removed after the run'
        check(covw, covw, pairs, f'{d}/odd[1]', rec_dir=d + '/')
        assert not glob.glob(glob.escape(f'{d}/odd[1]') + '/*.cov*'), 'also in a folder with a glob character'
        lines, bad, both, _ = check(same, other, pairs, f'{d}/o2', rec_dir=d + '/')
        assert bad == 4 and len(both) == 2, (bad, both)
        lines, bad, both, _ = check(nothing, nothing, pairs, f'{d}/o3', rec_dir=d + '/')
        assert not both, both            # two failed runs are no EQUAL
        assert not any('\tEQUAL\t' in l for l in lines if l.startswith(('paired', 'unpaired'))), 'ABSENT/ABSENT is never EQUAL'
        assert bad == 4, bad
        assert main([nothing, nothing, pairs, f'{d}/o4', '1', '-']) == 3, 'a run that wrote nothing is VOID'
    assert set(os.listdir('.')) == here, 'the self-test leaves no file in the folder it runs from'
    print('bytecheck self-test ok')


if __name__ == '__main__':
    if sys.argv[1:2] == ['--selftest']:
        self_test()
    elif len(sys.argv) == 7:
        sys.exit(main(sys.argv[1:]))
    else:
        sys.exit(__doc__)
