#!/usr/bin/env python3
"""Run bounded #250 checks or reduce local logs into compact public evidence.

No commits, network mutations or software timing. Native and Linux target
caches are separate; all Cargo work uses two jobs, no debug or incremental.
The nonblocking --gate is shared with any concurrent heavy local validation.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import time

STUDY = Path('docs/studies/embedded-glass-250')
LOGS = Path('target/4k-evidence')


def module(name):
    spec = importlib.util.spec_from_file_location(name, STUDY / (name + '.py'))
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def sources():
    names = subprocess.check_output(['git', 'ls-files', '--cached', '--others', '--exclude-standard'], text=True).splitlines()
    return {p: sha(p) for p in names if p.startswith(('crates/', 'examples/', 'bindings/', '.cargo/', '.github/'))
            or p in ('Cargo.toml', 'Cargo.lock') or p == str(STUDY / 'validate-4k.py')}


def gpu_plan(backend):
    plan = []
    for lane, flags in [('slug', []), ('bitmap', ['--no-default-features'])]:
        base = ['cargo', 'test', '--release', '--locked', '-p', 'mikui-wgpu', *flags, '--features', 'gpu-tests', '--lib']
        for label, scope, ignored in [
            ('output', 'qualify_host_exact_4k_output', True),
            ('backdrop', 'render::backdrop::', False),
            ('precision', 'precision_embedded_gpu', False),
        ]:
            plan.append((f'{backend}-{label}-{lane}', base + [scope, '--'] +
                         (['--ignored'] if ignored else []) + ['--nocapture', '--test-threads=1']))
    return plan


def run(args):
    LOGS.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
               CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_TEST_DEBUG='0', CARGO_PROFILE_RELEASE_DEBUG='0',
               CARGO_PROFILE_DEV_STRIP='none', CARGO_PROFILE_TEST_STRIP='none',
               CARGO_TARGET_DIR=str(Path(args.native_cache).resolve()),
               TMPDIR=str(LOGS.resolve()), RUST_TEST_THREADS='2',
               MIKUI_4K_OUTPUT_DIR=str((LOGS / 'metal-output').resolve()))
    if os.uname().sysname == 'Darwin':
        env.update(DEVELOPER_DIR='/Library/Developer/CommandLineTools',
                   SDKROOT='/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk',
                   CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER='/Library/Developer/CommandLineTools/usr/bin/clang')
    if args.phase == 'normal':
        previous = json.loads((STUDY / 'historical-22d95593/host-region-validation.json').read_text())
        plan = [(r['name'], r['commands'][0]) for r in previous['checks'][10:74]]
        assert len(plan) == 64
    elif args.phase == 'supplemental':
        plan = [(f'gpu-clippy-{lane}', ['cargo', 'clippy', '--locked', '-p', 'mikui-wgpu', *flags,
                 '--features', 'gpu-tests', '--all-targets', '--', '-D', 'warnings'])
                for lane, flags in [('slug', []), ('bitmap', ['--no-default-features'])]]
    else:
        plan = gpu_plan(args.phase)
    gate = Path(args.gate)
    gate.mkdir()  # Nonblocking. Never remove another owner or wait on it.
    (gate / 'owner').write_text(str(os.getpid()))
    before = sources()
    checks = []
    try:
        for name, command in plan:
            effective = command
            if args.phase == 'lavapipe':
                import shlex
                inner = '''set -euo pipefail
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json
if ! test -f "$VK_ICD_FILENAMES"; then export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json; fi
export VK_LAYER_PATH=/usr/share/vulkan/explicit_layer.d VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LOADER_LAYERS_ENABLE='*validation*' XDG_RUNTIME_DIR=/tmp/qualification-vulkan
mkdir -m 700 -p "$XDG_RUNTIME_DIR"
''' + shlex.join(command)
                effective = ['docker', 'run', '--rm', '--cpus=2', '--mount', f'type=bind,src={Path.cwd()},dst=/work,readonly',
                             '--mount', f'type=volume,source={args.linux_cache},dst=/target',
                             '--mount', 'type=volume,source=mikui-local-preflight-registry,dst=/usr/local/cargo/registry',
                             '--mount', 'type=volume,source=mikui-local-preflight-cargo-git,dst=/usr/local/cargo/git', '--workdir', '/work']
                for key in ('CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL', 'CARGO_PROFILE_DEV_DEBUG', 'CARGO_PROFILE_TEST_DEBUG', 'CARGO_PROFILE_RELEASE_DEBUG', 'CARGO_PROFILE_DEV_STRIP', 'CARGO_PROFILE_TEST_STRIP'):
                    effective += ['-e', key + '=' + env[key]]
                effective += ['-e', 'CARGO_TARGET_DIR=/target', 'mikui-local-preflight:lavapipe', 'bash', '-c', inner]
            print('RUN', name, flush=True)
            start = time.monotonic()
            log = LOGS / (name + '.log')
            runenv = dict(env)
            if command[1:2] == ['doc']:
                runenv['RUSTDOCFLAGS'] = '-D warnings'
            with log.open('wb') as stream:
                status = subprocess.run(effective, env=runenv, stdout=stream, stderr=subprocess.STDOUT).returncode
            content = log.read_text(errors='replace')
            totals = [tuple(map(int, t)) for t in re.findall(r'test result:.*?(\d+) passed; (\d+) failed; (\d+) ignored', content)]
            totals = [sum(t[i] for t in totals) for i in range(3)]
            checks.append(dict(name=name, command=command, exit_code=status, test_totals=totals,
                               seconds=round(time.monotonic()-start, 3), log_sha256=sha(log)))
            (LOGS / (args.phase + '-checks.json')).write_text(json.dumps(dict(source_sha256=before, checks=checks), indent=2)+'\n')
            print('PASS' if status == 0 else 'FAIL', name, totals, flush=True)
            if args.phase in ('metal', 'lavapipe') and status == 0:
                assert totals[0] > 0, 'GPU filter executed zero tests'
            if status and args.phase != 'supplemental':
                print(content[-6000:], flush=True)
                raise SystemExit(status)
        assert sources() == before, 'source changed during checks'
    finally:
        (gate / 'owner').unlink()
        gate.rmdir()


def evidence():
    prior = module('summarize-host-region')
    import gzip
    raw_path = STUDY / 'reconciled/host-region-raw.json.gz'
    raw = json.loads(gzip.decompress(raw_path.read_bytes()))
    prior.validate(raw)
    summary = prior.summarize(raw)
    summary['raw_sha256'] = hashlib.sha256(gzip.decompress(raw_path.read_bytes())).hexdigest()
    # Validate the reused complete artifact, rather than copying its raw logs.
    saved = json.loads((STUDY / 'reconciled/host-region-summary.json').read_text())
    assert summary == saved
    selected = [r for r in summary['timings'] if r['eligible'] and (r['width'], r['height']) == (3840, 2160)]
    assert len(selected) == 72 and all(r['passes_20_percent_gate'] for r in selected)
    controls = [r for r in summary['timings'] if r['eligible'] and r not in selected]
    result = dict(schema='host-exact-4k-qualification/1', decision='explicit per-call Apple M4 Max / Metal exact 4K opt-in; defaults unchanged',
                  reused_evidence=dict(raw=str(raw_path), raw_sha256=sha(raw_path),
                  summary_sha256=sha(STUDY / 'reconciled/host-region-summary.json'),
                  comparisons=72, passing=72, case_indices=sorted({r['case'] for r in selected}),
                  worst_gpu_median_ratio=max(r['gpu_ratio']['median'] for r in selected),
                  worst_gpu_p95_ratio=max(r['gpu_ratio']['p95'] for r in selected),
                  excluded_comparisons=len(controls), excluded_failures=sum(not r['passes_20_percent_gate'] for r in controls)))
    runs = []
    matrix = None
    for backend in ('metal', 'lavapipe'):
        for lane in ('slug', 'bitmap'):
            path = LOGS / f'{backend}-output-{lane}.log'
            content = path.read_text()
            assert re.search(r'test result: ok\. 1 passed; 0 failed;', content)
            records = [json.loads(line.split('qualification_json ', 1)[1]) for line in content.splitlines() if 'qualification_json ' in line]
            header, rows = records[0], records[1:]
            assert header['candidate'] == 'host-metal-m4-max-4k-regions-v1' and header['slug'] == (lane == 'slug')
            assert len(rows) == header['cases'] == 49
            assert ('Metal' if backend == 'metal' else 'Vulkan') in header['adapter']
            assert ('Apple M4 Max' if backend == 'metal' else 'llvmpipe') in header['adapter']
            axes = []
            for index, row in enumerate(rows):
                assert row['type'] == 'output' and row['case'] == index and row['mismatched_bytes'] == 0
                assert row['before_fnv1a64'] == row['after_fnv1a64'] and re.fullmatch('[0-9a-f]{16}', row['before_fnv1a64'])
                assert row['compared_bytes'] == row['width'] * row['height'] * 4
                fits = (row['width'], row['height']) == (3840, 2160) and row['source'] == row['output'] == 'Rgba8Unorm' and row['dpr'] in (1, 4) and row['radius'] in (64, 128) and not row['nonuniform']
                assert row['public_selected_draws'] == (row['selected_draws'] if backend == 'metal' else 0)
                assert row['selected_draws'] == (dict(quarter=1, grouped=3, mixed=2, edge=1, adjacent=2).get(row['layout'], 0) if fits else 0)
                assert row['memory']['scratch_logical_bytes'] == row['compared_bytes']
                assert row['memory']['host_source_output_logical_bytes'] == row['compared_bytes'] * 2
                axes.append({k: row[k] for k in ('width', 'height', 'dpr', 'radius', 'content', 'layout', 'source', 'output', 'nonuniform', 'selected_draws')})
            if matrix is None:
                matrix = axes
            assert matrix == axes, 'adapter/lane matrix differs'
            runs.append(dict(backend=backend, lane=lane, adapter=header['adapter'], cases=len(rows),
                             compared_bytes=sum(r['compared_bytes'] for r in rows), mismatched_bytes=0,
                             log_sha256=sha(path), before_equals_after_fnv1a64=[r['before_fnv1a64'] for r in rows]))
    result.update(matrix=matrix, output_runs=runs)
    checks = {}
    checked_sources = None
    for phase in ('normal', 'metal', 'lavapipe', 'supplemental'):
        data = json.loads((LOGS / (phase + '-checks.json')).read_text())
        assert data['source_sha256'] == sources(), 'evidence source no longer current'
        if checked_sources is None:
            checked_sources = data['source_sha256']
        assert data['source_sha256'] == checked_sources
        assert len(data['checks']) == dict(normal=64, metal=6, lavapipe=6, supplemental=2)[phase]
        assert all(r['exit_code'] == 0 for r in data['checks']) or phase == 'supplemental'
        checks[phase] = data['checks']
    result['checks'] = checks
    result['source_tree_sha256'] = hashlib.sha256(json.dumps(checked_sources, sort_keys=True).encode()).hexdigest()
    result['changed_source_sha256'] = {p: h for p, h in checked_sources.items() if p.endswith(('backdrop.rs', 'embedded.rs', 'embedded_backdrop.rs', 'host_region_study.rs', 'host_4k_qualification.rs', 'validate-4k.py'))}
    result['metal_png_sha256'] = {p.name: sha(p) for p in sorted((LOGS / 'metal-output').glob('*.png'))}
    assert len(result['metal_png_sha256']) == 4
    for lane in ('slug', 'bitmap'):
        assert result['metal_png_sha256'][lane+'-before-full.png'] == result['metal_png_sha256'][lane+'-after-bounded.png']
    (STUDY / '4k-qualification.json').write_text(json.dumps(result, indent=2, sort_keys=True)+'\n')
    print('Saved compact 4K evidence: 72 reused timing comparisons, 196 new exact output pairs.', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('phase', choices=('normal', 'metal', 'lavapipe', 'supplemental', 'evidence'))
    parser.add_argument('--gate', default='target/4k-validation.lock')
    parser.add_argument('--native-cache', default='target/4k-native')
    parser.add_argument('--linux-cache', default='mikui-250-4k-qualification')
    args = parser.parse_args()
    evidence() if args.phase == 'evidence' else run(args)


if __name__ == '__main__':
    main()
