#!/usr/bin/env python3
"""Reproduce #807 integration gates without committing, pushing or waiting for a gate.

Run heavy (all compilation/GPU checks), then artifacts; individual normal,
metal, linux and supplemental phases are also available. Compilation
requires --gate, --native-cache and --linux-cache (or their REGION_* environment
variables). Cache/gate locations and raw compiler logs remain local. The gate is
the existing local mkdir-based heavy-validation lock, acquired nonblocking only
for compilation/GPU phases and released on exit. Never remove another owner.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time

ROOT = Path.cwd()
STUDY = Path('docs/studies/embedded-glass-250')
LOGS = Path('target/region-evidence/reconciled')


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def sources():
    tracked = subprocess.check_output(['git', 'ls-files', '-z']).decode().split('\0')
    paths = [Path(p) for p in tracked if p and Path(p).is_file()
             and (p.startswith(('crates/', 'bindings/', 'examples/', '.cargo/', '.github/'))
                  or p in ('Cargo.toml', 'Cargo.lock', 'deny.toml'))]
    paths += [STUDY / n for n in ('summarize-host-region.py', 'validate-reconciled.py')]
    return {str(p): sha(p) for p in sorted(set(paths))}


def normal_plan(study):
    old = json.loads((study / 'historical-22d95593/host-region-validation.json').read_text())
    plan = []
    for row in old['checks'][10:74]:
        command = row['commands'][0].copy()
        # These historical bitmap gates included WgpuApp before the winit split.
        if row['name'] in ('wgpu-bitmap-test', 'wgpu-bitmap-build', 'wgpu-bitmap-clippy'):
            index = command.index('--no-default-features') + 1
            command[index:index] = ['--features', 'winit']
        plan.append((row['name'], command))
    assert len(plan) == 64
    return plan


def gpu_commands(backend, lanes=('slug', 'bitmap')):
    plan = []
    for lane, flags in [('slug', []), ('bitmap', ['--no-default-features'])]:
        if lane not in lanes:
            continue
        base = ['cargo', 'test', '--locked', '-p', 'mikui-wgpu', *flags, '--features', 'gpu-tests', '--lib']
        for label, name in [('focused', 'render::backdrop::'),
                            ('opacity', 'render::precision_embedded_gpu::layers::'),
                            ('precision', 'precision_embedded_gpu')]:
            plan.append((f'{backend}-{label}-{lane}', [*base, name, '--', '--nocapture', '--test-threads=1']))
        if backend == 'lavapipe':
            # The full suite includes retained WgpuApp readbacks.
            plan.append((f'{backend}-full-{lane}', [*base, '--features', 'winit', '--', '--test-threads=1']))
        release = [base[0], base[1], '--release', *base[2:]]
        plan.append((f'{backend}-quality-{lane}', [*release, 'compare_host_region_quality', '--', '--ignored', '--nocapture', '--test-threads=1']))
        if backend == 'metal':
            for run in range(1, 4):
                plan.append((f'{backend}-timing-{lane}-{run}', [*release, 'profile_host_region_seam', '--', '--ignored', '--nocapture', '--test-threads=1']))
    return plan


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('phase', choices=['heavy', 'normal', 'metal', 'linux', 'supplemental', 'artifacts'])
    parser.add_argument('--gate', default=os.environ.get('REGION_HEAVY_GATE'))
    parser.add_argument('--native-cache', default=os.environ.get('REGION_NATIVE_CACHE'))
    parser.add_argument('--linux-cache', default=os.environ.get('REGION_LINUX_CACHE'))
    parser.add_argument('--lane', choices=['slug', 'bitmap'], help='Run one text lane in the metal or linux phase')
    args = parser.parse_args()
    if args.lane and args.phase not in ('metal', 'linux'):
        parser.error('--lane requires metal or linux')
    phase_label = args.phase + ('-' + args.lane if args.lane else '')
    LOGS.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
               CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_TEST_DEBUG='0', CARGO_PROFILE_RELEASE_DEBUG='0',
               CARGO_PROFILE_DEV_STRIP='none', CARGO_PROFILE_TEST_STRIP='none',
               TMPDIR=str((ROOT / LOGS).resolve()), RUST_TEST_THREADS='2',
               GIT_CONFIG_COUNT='1', GIT_CONFIG_KEY_0='core.excludesFile', GIT_CONFIG_VALUE_0='/dev/null')
    cargo = Path(subprocess.check_output(['rustup', 'which', '--toolchain', 'stable', 'cargo'], env=env, text=True).strip())
    env['PATH'] = str(cargo.parent) + os.pathsep + env['PATH']
    if os.uname().sysname == 'Darwin':
        env.update(DEVELOPER_DIR='/Library/Developer/CommandLineTools',
                   SDKROOT='/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk',
                   CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER='/Library/Developer/CommandLineTools/usr/bin/clang')
    plan = []
    if args.phase in ('heavy', 'normal'):
        plan = normal_plan(STUDY)
    elif args.phase in ('metal', 'linux'):
        plan = gpu_commands('metal' if args.phase == 'metal' else 'lavapipe', (args.lane,) if args.lane else ('slug', 'bitmap'))
    elif args.phase == 'supplemental':
        plan = [('supplemental-gpu-clippy-' + lane,
                 ['cargo', 'clippy', '--locked', '-p', 'mikui-wgpu', *flags, '--features', 'gpu-tests', '--all-targets', '--', '-D', 'warnings'])
                for lane, flags in [('slug', []), ('bitmap', ['--no-default-features'])]]
    elif args.phase == 'artifacts':
        for name, script, raw in [
            ('historical', 'summarize-host-region.py', 'historical-22d95593/host-region-raw.json.gz'),
            ('selective', 'summarize-downsample.py', 'selective-raw.json.gz'),
            ('downsample', 'summarize-downsample.py', 'downsample-raw.json.gz')]:
            plan.append((name + '-roundtrip', ['python3', str(STUDY / script), '--from-raw', str(STUDY / raw), '--output', str(LOGS / (name + '-reproduced')),
                        *(['--self-test'] if name == 'historical' else ['--candidate', 'selective'] if name == 'selective' else [])]))
        plan += [('fmt', ['cargo', 'fmt', '--all', '--', '--check']),
                 ('whitespace', ['git', 'diff', '--check']),
                 ('staged-whitespace', ['git', 'diff', '--cached', '--check'])]
    if args.phase == 'heavy':
        plan += gpu_commands('metal') + gpu_commands('lavapipe')
        plan += [('supplemental-gpu-clippy-' + lane,
                  ['cargo', 'clippy', '--locked', '-p', 'mikui-wgpu', *flags, '--features', 'gpu-tests', '--all-targets', '--', '-D', 'warnings'])
                 for lane, flags in [('slug', []), ('bitmap', ['--no-default-features'])]]
    before = sources()
    lock = None
    if args.phase != 'artifacts':
        if not (args.gate and args.native_cache and args.linux_cache):
            parser.error('compilation requires explicit documented gate and compatible scoped cache locations')
        lock = Path(args.gate)
        try:
            lock.mkdir()
        except FileExistsError:
            raise SystemExit('Heavy gate occupied; no waiting loop or owner mutation performed.')
        (lock / 'region-250-reconciled-owner').write_text(str(os.getpid()))
        env['CARGO_TARGET_DIR'] = str(Path(args.native_cache).resolve())
    results = []
    try:
        for name, command in plan:
            effective = command
            if name.startswith('lavapipe-'):
                import shlex
                inner = '''set -euo pipefail
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json
if ! test -f "$VK_ICD_FILENAMES"; then export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json; fi
export VK_LAYER_PATH=/usr/share/vulkan/explicit_layer.d VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LOADER_LAYERS_ENABLE='*validation*' XDG_RUNTIME_DIR=/tmp/region-vulkan
mkdir -m 700 -p "$XDG_RUNTIME_DIR"
''' + shlex.join(command)
                effective = ['docker', 'run', '--rm', '--cpus=2', '--mount', f'type=bind,src={ROOT},dst=/work,readonly',
                             '--mount', f'type=volume,source={args.linux_cache},dst=/target',
                             '--mount', 'type=volume,source=mikui-local-preflight-registry,dst=/usr/local/cargo/registry',
                             '--mount', 'type=volume,source=mikui-local-preflight-cargo-git,dst=/usr/local/cargo/git',
                             '--workdir', '/work']
                for key in ('CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL', 'CARGO_PROFILE_DEV_DEBUG', 'CARGO_PROFILE_TEST_DEBUG', 'CARGO_PROFILE_RELEASE_DEBUG', 'CARGO_PROFILE_DEV_STRIP', 'CARGO_PROFILE_TEST_STRIP'):
                    effective += ['-e', key + '=' + env[key]]
                effective += ['-e', 'CARGO_TARGET_DIR=/target', 'mikui-local-preflight:lavapipe', 'bash', '-c', inner]
            print('RUN', name, flush=True)
            start = time.monotonic()
            runenv = dict(env)
            if command[1:2] == ['doc']:
                runenv['RUSTDOCFLAGS'] = '-D warnings'
            log = LOGS / (phase_label + '-' + name + '.log')
            with log.open('wb') as stream:
                status = subprocess.run(effective, env=runenv, stdout=stream, stderr=subprocess.STDOUT).returncode
            content = log.read_bytes()
            totals = [tuple(map(int, t)) for t in re.findall(rb'test result:.*?(\d+) passed; (\d+) failed; (\d+) ignored', content)]
            normalized = [arg.replace(str(ROOT), '$PWD').replace(args.linux_cache, '<compatible-scoped-linux-cache>') if args.linux_cache else arg.replace(str(ROOT), '$PWD') for arg in effective]
            results.append(dict(name=name, commands=[normalized], exit_code=status,
                                seconds=round(time.monotonic() - start, 3), log=str(log), log_sha256=sha(log),
                                test_totals=[sum(t[i] for t in totals) for i in range(3)]))
            if command[1:2] == ['doc']:
                results[-1]['environment'] = {'RUSTDOCFLAGS': '-D warnings'}
            (LOGS / (phase_label + '-checks.json')).write_text(json.dumps(dict(source_sha256=before, checks=results), indent=2) + '\n')
            print('PASS' if status == 0 else 'FAIL', name, results[-1]['test_totals'], results[-1]['seconds'], flush=True)
            if not status and name.startswith(('metal-', 'lavapipe-')):
                assert results[-1]['test_totals'][0] > 0, 'GPU filter matched no executed tests'
            if status and not name.startswith('supplemental-'):
                print(content.decode(errors='replace')[-6000:], flush=True)
                raise SystemExit(status)
        assert sources() == before, 'Source changed during validation'
        if args.phase == 'artifacts':
            for name in ('historical', 'selective', 'downsample'):
                original = STUDY / 'historical-22d95593' if name == 'historical' else STUDY
                prefix = 'host-region' if name == 'historical' else name
                for suffix in ('raw.json.gz', 'summary.json'):
                    filename = prefix + '-' + suffix
                    assert (original / filename).read_bytes() == (LOGS / (name + '-reproduced') / filename).read_bytes(), filename
            print('All three prior raw/summary artifacts reproduce byte-for-byte.', flush=True)
    finally:
        if lock is not None:
            (lock / 'region-250-reconciled-owner').unlink()
            lock.rmdir()


if __name__ == '__main__':
    main()
