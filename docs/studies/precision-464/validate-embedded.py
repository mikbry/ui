#!/usr/bin/env python3
"""Locked, sequential #464 integration checks. Run from the checkout root.

Uses one scoped Cargo target, two compilation jobs, no debug info/incremental.
Logs (which can contain local paths) stay ignored; the manifest is sanitized.
GPU execution here is Metal on macOS, Lavapipe on Linux; never silently skip.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

root = Path.cwd()
host_features = '--host-features' in sys.argv
retry_failed = '--retry-failed' in sys.argv
opacity = '--opacity' in sys.argv
card = '--card' in sys.argv
gpu_only = '--gpu-only' in sys.argv
study = 'card' if card else 'opacity' if opacity else 'embedded'
base = Path('target/precision-464') / study
out = root / base / ('gpu-validation' if gpu_only else
                     'host-feature-validation' if host_features else
                     'validation-rechecks' if retry_failed else 'validation')
target_cache = f'target/{study}-native'
out.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
           CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_TEST_DEBUG='0',
           CARGO_TARGET_DIR=str(root / target_cache),
           TMPDIR=str(out))
if opacity or card:
    env.update(CARGO_PROFILE_DEV_STRIP='none', CARGO_PROFILE_TEST_STRIP='none',
               RUST_TEST_THREADS='2')
stable_cargo = Path(subprocess.check_output(
    ['rustup', 'which', *(['--toolchain', 'stable'] if os.uname().sysname == 'Darwin' else []),
     'cargo'], text=True).strip())
env['PATH'] = str(stable_cargo.parent) + os.pathsep + env['PATH']
if os.uname().sysname == 'Darwin':
    env['DEVELOPER_DIR'] = '/Library/Developer/CommandLineTools'
    env['SDKROOT'] = '/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk'

commands = [['cargo', 'fmt', '--all', '--', '--check'], ['git', 'diff', '--check']]
workspace = ['--workspace', '--exclude', 'console-showcase', '--exclude',
             'web-showcase', '--exclude', 'native-showcase', '--exclude', 'mikui-py']

def suite(args, test_extra=()):
    for verb in ['test', 'build', 'clippy']:
        cmd = ['cargo', verb, '--locked', *args]
        cmd += list(test_extra) if verb == 'test' else ['--all-targets']
        if verb == 'clippy':
            cmd += ['--', '-D', 'warnings']
        commands.append(cmd)

suite(workspace)
commands.append(['cargo', 'doc', '--locked', *workspace, '--no-deps'])
for package in ['console-showcase', 'web-showcase', 'native-showcase', 'mikui-py']:
    suite(['-p', package])
for package in ['mikui-core', 'mikui-runtime', 'mikui-text', 'mikui-web',
                'mikui-console', 'mikui-vector2d', 'mikui-vector2d-wgpu']:
    suite(['-p', package, '--all-features'])
for feature in ['console', 'web']:
    suite(['-p', 'mikui-c', '--no-default-features', '--features', feature])
for feature in [None, 'web', 'console', 'wgpu', 'wgpu,slug']:
    args = ['-p', 'mikui', '--no-default-features']
    if feature:
        args += ['--features', feature]
    suite(args)
# The ordinary bitmap suite includes WgpuApp owner-frame tests.
bitmap_args = ['-p', 'mikui-wgpu', '--no-default-features']
suite([*bitmap_args, '--features', 'winit'])
suite(['-p', 'mikui-web', '--features', 'webgpu'])
commands.append(['cargo', 'test', '--locked', '-p', 'mikui-wgpu', '--all-features', '--no-run'])
for bitmap in [False, True]:
    for name in ['precision_embedded_gpu', 'precision_gpu', 'precision_opaque_gpu',
                 'present_premultiply_gpu', 'host_glass_probe']:
        commands.append(['cargo', 'test', '--locked', '-p', 'mikui-wgpu',
                         *(['--no-default-features'] if bitmap else []),
                         '--features', 'gpu-tests', '--lib', name, '--', '--nocapture'])
for package, extra in [('precision-canvas', []), ('mikui-web', ['--features', 'webgpu', '--lib']),
                       ('mikui-wgpu', ['--no-default-features', '--lib'])]:
    for verb in ['build', 'clippy']:
        commands.append(['cargo', verb, '--locked', '-p', package, *extra,
                         '--target', 'wasm32-unknown-unknown',
                         *(['--', '-D', 'warnings'] if verb == 'clippy' else [])])
commands.append(['node', '--test', 'docs/studies/precision-464/model.test.mjs',
                 'docs/studies/precision-464/adapter-evidence.test.mjs'])
# Deliberately strict; retain existing optional GPU lint failures as evidence.
commands.append(['cargo', 'clippy', '--locked', '-p', 'mikui-wgpu', '--features',
                 'gpu-tests', '--lib', '--tests', '--', '-D', 'warnings'])

if host_features:
    commands = []
    suite(['-p', 'gamepad-scroll', '--features', 'game'])
    suite(['-p', 'host-embed-wgpu', '--all-features'])
    suite(['-p', 'host-embed-wgpu', '--no-default-features'])
    suite(['-p', 'host-embed-bevy', '--features', 'bevy'])
    commands.append(['cargo', 'doc', '--locked', '-p', 'host-embed-bevy',
                     '--features', 'bevy', '--no-deps'])

if gpu_only:
    commands = []
    for bitmap in [False, True]:
        args = ['-p', 'mikui-wgpu', *(['--no-default-features'] if bitmap else []),
                '--features', 'gpu-tests']
        commands.append(['cargo', 'test', '--locked', *args, '--lib',
                         'precision_embedded_gpu', '--', '--nocapture'])
        if os.uname().sysname != 'Darwin':
            # The full suite includes retained WgpuApp readbacks.
            commands.append(['cargo', 'test', '--locked', *args, '--features', 'winit'])
        commands.append(['cargo', 'build', '--locked', *args, '--all-targets'])
        commands.append(['cargo', 'clippy', '--locked', *args, '--all-targets', '--', '-D', 'warnings'])

if retry_failed:
    previous = json.loads((root / base / 'validation/manifest.json').read_text())
    commands = [c['command'] for c in previous['checks'] if c['status'] != 0]
    # Older manifests predate the winit split. Leave GPU and wasm rows alone.
    for command in commands:
        if command[3:6] == bitmap_args and '--features' not in command and '--target' not in command:
            command[6:6] = ['--features', 'winit']

manifest = {'environment': {k: env[k] for k in ['CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL',
            'CARGO_PROFILE_DEV_DEBUG', 'CARGO_PROFILE_TEST_DEBUG']},
            'target': target_cache, 'checks': []}
if card:
    manifest['compiler'] = subprocess.check_output(['rustc', '-V'], env=env, text=True).strip()
    manifest['source_sha256'] = {
        p: hashlib.sha256((root / p).read_bytes()).hexdigest()
        for p in ['Cargo.toml', 'Cargo.lock',
                  'crates/wgpu/src/render/precision_card_gpu.rs',
                  'crates/wgpu/src/render/precision_embedded_gpu.rs',
                  'crates/wgpu/src/render/precision_embedded_layers_gpu.rs',
                  'crates/wgpu/src/render/embedded.rs',
                  'crates/wgpu/src/render/embedded_backdrop.rs',
                  'crates/wgpu/src/render/embedded_layers.rs']
    }
for i, command in enumerate(commands):
    log = out / f'{i:03}.log'
    step_env = dict(env)
    if command[1:2] == ['doc']:
        step_env['RUSTDOCFLAGS'] = '-D warnings'
    start = time.monotonic()
    with log.open('wb') as stream:
        status = subprocess.run(command, env=step_env, stdout=stream, stderr=subprocess.STDOUT).returncode
    manifest['checks'].append({'command': command, 'status': status,
        'seconds': round(time.monotonic() - start, 2), 'log': str(log.relative_to(root)),
        'log_sha256': hashlib.sha256(log.read_bytes()).hexdigest()})
    (out / 'manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    print(f'{i:03} status={status} ' + ' '.join(command), flush=True)
raise SystemExit(any(check['status'] for check in manifest['checks']))
