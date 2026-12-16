#!/usr/bin/env python3
"""Measure verify_audit.py in a fresh delegated Linux cgroup v2 subtree."""
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import time

ROOT = Path('/sys/fs/cgroup')
LIMIT = 2 ** 31
HERE = Path(__file__).resolve().parent


def group(pid):
    line, = (Path('/proc') / str(pid) / 'cgroup').read_text().splitlines()
    if not line.startswith('0::/') or '..' in line.split('/'):
        raise ValueError(f'not a unified, visible cgroup: {line}')
    return ROOT / line[4:]


def counters(path):
    return {key: int(n) for key, n in map(str.split, path.read_text().splitlines())}


def memory_sample(app):
    stats = counters(app / 'memory.stat')
    sample = {key: int((app / key).read_text()) for key in
              ('memory.current', 'memory.peak', 'memory.swap.current', 'memory.swap.peak')}
    sample.update({key: stats[key] for key in ('anon', 'file', 'kernel', 'inactive_file')})
    sample.update({key: stats.get(key) for key in
                   ('file_dirty', 'file_writeback', 'pgscan_direct', 'pgsteal_direct')})
    sample['memory.events.max'] = counters(app / 'memory.events')['max']
    # PSI is optional. Its cumulative stall times are in microseconds.
    pressure = app / 'memory.pressure'
    if pressure.is_file():
        for line in pressure.read_text().splitlines():
            kind, *fields = line.split()
            sample[f'memory.pressure.{kind}.us'] = int(dict(field.split('=') for field in fields)['total'])
    return sample


def limits(path):
    return {key: (path / key).read_text().strip() for key in
            ('memory.max', 'memory.high', 'memory.swap.max', 'cpu.max', 'pids.max')
            if (path / key).exists()}


def launcher(directory, name, target, binary):
    # Bash builtins only until exec. Never fork a checker in the measured group.
    script = directory / name
    script.write_text(f'''#!/bin/bash
set -eu
trap 'echo failed >> "$0.failed"' EXIT
dest={shlex.quote(str(target))}
printf '%s\\n' "$$" > "$dest/cgroup.procs"
read -r cg < /proc/self/cgroup
[[ "$cg" == "0::${{dest#/sys/fs/cgroup}}" ]]
found=0
while read -r pid; do
    if [[ "$pid" == "$$" ]]; then found=1; break; fi
done < "$dest/cgroup.procs"
[[ "$found" == 1 ]]
printf '%s %s %s\\n' "$$" "{name}" "$1" >> {shlex.quote(str(directory / 'starts'))}
exec {shlex.quote(str(binary.resolve(strict=True)))} "$@"
''')
    script.chmod(0o700)
    return script


def members(path):
    result = {}
    for pid in (path / 'cgroup.procs').read_text().split():
        try:
            name = Path(f'/proc/{pid}/comm').read_text().strip()
            actual = group(pid)
        except (FileNotFoundError, ProcessLookupError):
            continue  # Exited between reads.
        if actual != path:
            if pid in (path / 'cgroup.procs').read_text().split():
                raise RuntimeError(f'inconsistent membership for {pid}')
            continue  # Launcher moved between reads.
        result[pid] = name
    return result


def measure(args, app, browser, observer):
    directory = args.work
    binary = launcher(directory, 'app-entry', app, args.binary)
    command = [sys.executable, str(HERE / 'verify_audit.py'), '--binary', str(binary),
               '--work', str(directory / 'run'), '--pages', str(args.pages)]
    env = os.environ.copy()
    if args.render:
        env['SONJOO_CHROMIUM'] = str(launcher(directory, 'web-entry', browser, Path(env['SONJOO_CHROMIUM'])))
        command += ['--mode', 'render']
    if args.worker_budget_bytes is not None:
        command += ['--worker-budget-bytes', str(args.worker_budget_bytes)]
    (app / 'memory.max').write_text(str(LIMIT))
    (app / 'memory.swap.max').write_text('0')
    hierarchy = {str(p): limits(p) for p in (app, *app.parents) if p == ROOT or ROOT in p.parents}
    (directory / 'limits.json').write_text(json.dumps(hierarchy, indent=2))
    if limits(app)['memory.max'] != str(LIMIT) or limits(app)['memory.swap.max'] != '0':
        raise RuntimeError('limits not applied')
    before = counters(app / 'memory.events')
    start = time.monotonic()
    seen = set()
    observed_app = False
    wrong = set()
    with (directory / 'samples.jsonl').open('w') as log, subprocess.Popen(command, env=env) as verifier:
        while True:
            status = verifier.poll()
            workers, web, outside = map(members, (app, browser, observer))
            seen.update(web.values())
            observed_app |= 'sonjoo' in workers.values()
            if str(os.getpid()) not in outside:
                raise RuntimeError('observer left its subgroup')
            for pid, name in workers.items():
                if name not in ('sonjoo', 'app-entry', 'web-entry', 'bash'):
                    wrong.add((pid, name))
            for pid, name in outside.items():
                if name.startswith(('sonjoo', 'chromium', 'chrome')):
                    wrong.add((pid, name))
            for pid, name in web.items():
                if name.startswith(('sonjoo', 'python')):
                    wrong.add((pid, name))
            sample = memory_sample(app)
            sample.update(seconds=time.monotonic() - start, workers=workers, browser=web,
                          observer=outside, cpu=counters(app / 'cpu.stat')['usage_usec'])
            print(json.dumps(sample), file=log, flush=True)
            if status is not None:
                break
            time.sleep(0.05)
    events = {k: v - before[k] for k, v in counters(app / 'memory.events').items()}
    starts = [line.split() for line in (directory / 'starts').read_text().splitlines()]
    result = dict(final=sample, events=events, swapEvents=counters(app / 'memory.swap.events'),
                  badPlacement=sorted(wrong), browserNames=sorted(seen), verifierExit=status)
    (directory / 'cgroup.json').write_text(json.dumps(result, indent=2))
    print(json.dumps(result), flush=True)
    if (status or wrong or workers or web or not observed_app or any(directory.glob('*.failed'))
            or not 0 < sample['memory.peak'] <= LIMIT
            or sample['memory.swap.peak'] or events['oom'] or events['oom_kill']
            or [op for _, name, op in starts if name == 'app-entry'] != ['audit', 'report']
            or any(name == 'web-entry' for _, name, _ in starts) != args.render
            or bool({'chromium', 'chrome'} & seen) != args.render
            or json.loads((directory / 'run/receipt.json').read_text())['verified'] is not True):
        raise SystemExit('invalid measurement or failed workload')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--work', type=Path, required=True)
    parser.add_argument('--pages', type=int, required=True)
    parser.add_argument('--render', action='store_true')
    parser.add_argument('--worker-budget-bytes', type=int)
    args = parser.parse_args()
    observer = group('self')
    if observer.name != 'observer' or not __debug__ or os.getenv('SONJOO_CHROMIUM_NO_SANDBOX') == '1':
        parser.error('use a delegated observer subgroup, Python assertions and browser sandbox')
    args.work = args.work.resolve()
    args.work.mkdir(mode=0o700)
    control = observer.parent / 'cgroup.subtree_control'
    if 'memory' not in control.read_text().split():
        control.write_text('+memory')
    with ExitStack() as cleanup:
        app, browser = (observer.parent / f'{role}-{os.getpid()}' for role in ('app', 'browser'))
        for leaf in (app, browser):
            leaf.mkdir()
            cleanup.callback(leaf.rmdir)
        measure(args, app, browser, observer)
