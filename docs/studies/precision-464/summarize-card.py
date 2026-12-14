#!/usr/bin/env python3
"""Compact #464 evidence from four successful native captures and run ledgers.

Run from the checkout root. --capture BACKEND:LANE:LOG requires metal and
lavapipe, each with slug and bitmap. --ledger BACKEND:SUITE:MANIFEST may repeat.
Only relative log paths, hashes, commands and test summaries are exported.
"""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--capture', action='append', required=True)
parser.add_argument('--ledger', action='append', required=True)
parser.add_argument('--out', type=Path, default=Path('target/precision-464/card'),
                    help='export directory (default: %(default)s)')
parser.add_argument('--check', action='store_true', help='verify existing exports without writing')
args = parser.parse_args()
root = Path.cwd()


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def relative(path):
    return str(path.resolve().relative_to(root))


def summaries(text):
    return re.findall(r'^test result: .*$', text, re.MULTILINE)


def neutral(pixel):
    assert pixel[:3] == [pixel[0]] * 3 and pixel[3] == 255, pixel
    return pixel[0]


def key(record):
    return record['format'], record['case'], record['group_opacity']


sources = ['Cargo.toml', 'Cargo.lock', 'crates/wgpu/src/types.rs',
           'crates/wgpu/src/theme.rs', 'crates/wgpu/src/components/card.rs',
           'crates/wgpu/src/render/precision_card_gpu.rs',
           'crates/wgpu/src/render/precision_embedded_gpu.rs',
           'crates/wgpu/src/render/precision_embedded_layers_gpu.rs',
           'crates/wgpu/src/render/embedded.rs',
           'crates/wgpu/src/render/embedded_backdrop.rs',
           'crates/wgpu/src/render/embedded_layers.rs',
           'crates/wgpu/src/render/shadow.wgsl',
           'crates/wgpu/src/render/present.wgsl',
           'docs/studies/precision-464/validate-embedded.py',
           'docs/studies/precision-464/summarize-card.py']
identity = {'base': subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip(),
            'source_sha256': {p: sha(Path(p)) for p in sources}}
captures = []
records = defaultdict(list)
seen = set()
for spec in args.capture:
    backend, lane, filename = spec.split(':', 2)
    assert (backend, lane) not in seen
    seen.add((backend, lane))
    path = Path(filename)
    text = path.read_text()
    blobs = [json.loads(line.split('PRECISION_CARD_JSON=', 1)[1])
             for line in text.splitlines() if 'PRECISION_CARD_JSON=' in line]
    assert len(blobs) == 1 and summaries(text)
    assert all('0 failed' in s for s in summaries(text))
    assert 'native_card_halo_consumer_recipe_and_tuning_limits ... ok' in text
    blob = blobs[0]
    assert blob['slug_feature'] == (lane == 'slug')
    assert ('backend: Metal' if backend == 'metal' else 'backend: Vulkan') in blob['adapter']
    if backend == 'lavapipe':
        assert 'device_type: Cpu' in blob['adapter'] and 'llvmpipe' in blob['adapter']
    rs = blob['records']
    assert len(rs) == (296 if lane == 'slug' else 148)
    assert len({(key(r), r['host_samples'], r['font_slug']) for r in rs}) == len(rs)
    assert {r['host_samples'] for r in rs} == {1, 4}
    assert {r['font_slug'] for r in rs} == ({False, True} if lane == 'slug' else {False})
    assert max(r['oracle_max_delta'] for r in rs) <= 3
    assert max(r['present_view_max_delta'] for r in rs) <= 1
    controls = [c for r in rs for c in r['transfer_controls']]
    assert len(controls) == (8 if lane == 'slug' else 4)
    assert min(c['max_delta'] for c in controls) > 16
    captures.append({'backend': backend, 'lane': lane, 'adapter': blob['adapter'],
                     'log': relative(path), 'log_sha256': sha(path),
                     'test_summaries': summaries(text), 'records': len(rs),
                     'oracle_max_delta': max(r['oracle_max_delta'] for r in rs),
                     'present_view_max_delta': max(r['present_view_max_delta'] for r in rs),
                     'transfer_controls': len(controls),
                     'minimum_transfer_max_delta': min(c['max_delta'] for c in controls)})
    records[backend].extend(rs)
assert seen == {(b, l) for b in ['metal', 'lavapipe'] for l in ['slug', 'bitmap']}

tables = {}
for backend, rs in records.items():
    groups = defaultdict(list)
    for r in rs:
        groups[key(r)].append(r)
    assert len(groups) == 74
    table = []
    for k, values in groups.items():
        first = values[0]
        fields = ['probes', 'bottom_row', 'exterior_peak', 'ordered',
                  'bounded_ordered', 'css_per_layer', 'resolved_alpha']
        assert len(values) == 6  # Slug-build bitmap + Slug + feature-off bitmap, each 1x/4x.
        assert all(all(v[f] == first[f] for f in fields) for v in values)
        outside, halo, interior = [neutral(p['display']) for p in first['probes']]
        peak = first['exterior_peak']
        assert peak == [peak[0]] * 3
        bounded = outside < halo < interior and peak[0] < interior
        assert bounded == first['bounded_ordered']
        opacity = first['group_opacity']
        if first['format'] == 'Rgba8UnormSrgb' and opacity != 0:
            required = {'css_028', 'css_03'} if opacity is not None else {
                'css_02', 'css_025', 'css_028', 'css_03'}
            if first['case'] in required:
                assert bounded
        if first['format'] == 'Rgba8Unorm':
            assert not bounded
        if first['case'] == 'no_shadow' or opacity == 0:
            assert halo == outside and not bounded
        table.append({'format': k[0], 'case': k[1], 'group_opacity': k[2],
                      'css_per_layer': first['css_per_layer'],
                      'resolved_alpha': first['resolved_alpha'],
                      'raw': [neutral(p['raw']) for p in first['probes']],
                      'display': [outside, halo, interior], 'exterior_peak': peak[0],
                      'bounded_ordered': bounded,
                      'bottom_row': [neutral(p) for p in first['bottom_row']],
                      'oracle_max_delta': max(v['oracle_max_delta'] for v in values),
                      'present_view_max_delta': max(v['present_view_max_delta'] for v in values)})
    tables[backend] = table

result = dict(identity, captures=captures, summary={
    'measured_records': sum(c['records'] for c in captures),
    'frames_per_record': 2, 'spatial_rows_per_backend': 74,
    'spatial_bytes_equal_across_host_samples_and_text_lanes': True,
    'neutral_pixel_encoding': '[value, value, value, 255]',
    'probe_order': [[8, 8], [96, 104], [96, 80]],
    'bottom_row_y': list(range(104, 113)),
    'oracle_max_delta': max(c['oracle_max_delta'] for c in captures),
    'present_view_max_delta': max(c['present_view_max_delta'] for c in captures),
    'transfer_controls': sum(c['transfer_controls'] for c in captures),
    'minimum_transfer_max_delta': min(c['minimum_transfer_max_delta'] for c in captures),
}, tables=tables)

checks = []
diagnostic_sources = set()
for spec in args.ledger:
    backend, suite, filename = spec.split(':', 2)
    manifest_path = Path(filename)
    manifest = json.loads(manifest_path.read_text())
    for p, digest in manifest.get('source_sha256', {}).items():
        assert sha(Path(p)) == digest, p
    for c in manifest['checks']:
        assert not any(arg.startswith('/') for arg in c['command']), 'absolute command argument'
        log = manifest_path.parent / Path(c['log']).name
        assert sha(log) == c['log_sha256'], log
        text = log.read_text()
        check = dict(c, backend=backend, suite=suite, log=relative(log),
                     test_summaries=summaries(text))
        if c['status']:
            assert c['command'][1] == 'clippy'
            locations = sorted(set(re.findall(r'(?:-->|:::) (crates/[^:]+):\d+:\d+', text)))
            assert locations
            diagnostic_sources.update(locations)
            check['diagnostic_sources'] = locations
        checks.append(check)
for p in diagnostic_sources:
    assert Path(p).read_bytes() == subprocess.check_output(['git', 'show', 'HEAD:' + p])
effective = {(c['backend'], tuple(c['command'])): c for c in checks}
validation = dict(identity, environment={
    'CARGO_BUILD_JOBS': '2', 'CARGO_INCREMENTAL': '0',
    'CARGO_PROFILE_DEV_DEBUG': '0', 'CARGO_PROFILE_TEST_DEBUG': '0',
    'CARGO_PROFILE_DEV_STRIP': 'none', 'CARGO_PROFILE_TEST_STRIP': 'none',
    'RUST_TEST_THREADS': '2'},
    target='target/card-native (separate Metal and Linux storage)',
    summary={'recorded_commands': len(checks),
             'recorded_passes': sum(c['status'] == 0 for c in checks),
             'effective_commands': len(effective),
             'effective_passes': sum(c['status'] == 0 for c in effective.values()),
             'remaining_optional_gpu_clippy_failures': sum(c['status'] != 0 for c in effective.values()),
             'all_failed_diagnostic_sources_equal_base': True},
    diagnostic_source_sha256={p: sha(Path(p)) for p in sorted(diagnostic_sources)}, checks=checks)
args.out.mkdir(parents=True, exist_ok=True)
for name, data in [('card-results.json', result), ('card-validation.json', validation)]:
    # One row/check per line keeps the complete ledger reviewable without huge arrays.
    tail_key = 'tables' if name == 'card-results.json' else 'checks'
    tail = data.pop(tail_key)
    prefix = json.dumps(data, indent=2)[:-2]
    compact = lambda row: json.dumps(row, separators=(',', ':'))
    if tail_key == 'tables':
        sections = [f'    {json.dumps(backend)}: [\n' +
                    ',\n'.join('      ' + compact(row) for row in rows) + '\n    ]'
                    for backend, rows in tail.items()]
        suffix = '  "tables": {\n' + ',\n'.join(sections) + '\n  }'
    else:
        suffix = '  "checks": [\n' + ',\n'.join('    ' + compact(row) for row in tail) + '\n  ]'
    exported = prefix + ',\n' + suffix + '\n}\n'
    if args.check:
        assert (args.out / name).read_text() == exported, name
    else:
        (args.out / name).write_text(exported)
print(json.dumps({'measurements': result['summary'], 'validation': validation['summary']}, indent=2))
