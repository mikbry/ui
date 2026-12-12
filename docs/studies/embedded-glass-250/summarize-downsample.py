#!/usr/bin/env python3
"""Validate complete #250 candidate matrices; retain raw samples in gzip JSON.

Usage: summarize-downsample.py --output DIR LOG [LOG ...]
Only downsample_json records are retained, never local build paths. Each
header starts one independent data set (the Lavapipe runner runs both lanes).
"""

import argparse
import gzip
import hashlib
import json
import math
import statistics
from collections import defaultdict
from pathlib import Path

SIZES = [(127, 73), (640, 360), (1920, 1080), (3840, 2160)]
CONTENTS = ['scene', 'grid', 'alpha', 'edge']
RADII = [16, 32, 64, 128]
LAYOUTS = ['full', 'quarter', 'overlap']
CANDIDATES = {'half': 'half-bilinear-physical-taps-v1',
              'selective': 'selective-full-resolution-halo-v1'}


def expected_quality():
    return {(w, h, c, r, layout) for w, h in SIZES for c in CONTENTS
            for r in RADII for layout in LAYOUTS}


def expected_timing():
    result = set()
    for w, h in SIZES[1:]:
        for c in ['scene', 'alpha']:
            for r in RADII:
                for layout in ['empty'] + LAYOUTS:
                    if w == 640 and (c != 'scene' or r != 128 or layout == 'overlap'):
                        continue
                    if layout == 'empty' and (c != 'scene' or r != 128):
                        continue
                    result.add((w, h, c, r, layout))
    return result


def key(sample):
    return tuple(sample[k] for k in ['width', 'height', 'content', 'radius', 'layout'])


def stats(values):
    values = sorted(values)
    return {'median': statistics.median(values),
            'p95': values[math.ceil(0.95 * len(values)) - 1]}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_header(record):
    require(record['type'] in ['quality_header', 'timing_header'], 'unexpected header')
    require(record['schema'] == 1, 'unsupported schema')
    require(record['candidate'] in CANDIDATES.values(),
            'candidate configuration changed')
    require(isinstance(record['slug'], bool), 'missing feature lane')


def parse(paths):
    datasets = []
    for path in paths:
        current = None
        for line in Path(path).read_text().splitlines():
            if line.startswith('test result:') and current is not None:
                require('test result: ok.' in line, 'experiment failed')
                current['completed'] = True
            # With one libtest thread, its "test name ... " prefix can share
            # the first stderr line when stdout/stderr are redirected together.
            if 'downsample_json ' not in line:
                continue
            record = json.loads(line.partition('downsample_json ')[2])
            if record['type'].endswith('_header'):
                check_header(record)
                current = {'header': record, 'records': [], 'completed': False}
                datasets.append(current)
            else:
                require(current is not None, 'sample without header')
                require(record['type'] + '_header' == current['header']['type'],
                        'mixed experiment types')
                current['records'].append(record)
    require(bool(datasets), 'no experiment data')
    for dataset in datasets:
        require(dataset.pop('completed'), 'missing successful experiment completion')
    return datasets


def quality_summary(dataset):
    records = dataset['records']
    header = dataset['header']
    require(header['threshold'] == {'mae_byte': 1, 'p99_byte': 4, 'max_byte': 16},
            'quality limits changed')
    require(len(records) == len(expected_quality()), 'quality count mismatch')
    require({key(s) for s in records} == expected_quality(), 'quality matrix incomplete')
    for s in records:
        require(s['dpr'] == 1, 'unexpected DPR')
        m = s['metrics']
        require(m['outside_mismatches'] == 0, 'coverage regression')
        required = {'covered', 'pane_edge', 'interior', 'alpha', 'outside_mismatches'}
        if s['layout'] == 'overlap':
            required.add('overlap')
        require(set(m) == required, 'missing or unexpected quality regions')
        for name in required - {'outside_mismatches'}:
            metric = m[name]
            require(metric['n'] > 0, 'empty quality region')
            require(all(math.isfinite(metric[k]) for k in ['mae_byte', 'rmse_byte']),
                    'nonfinite quality measurement')
            require(0 <= metric['p99_byte'] <= metric['max_byte'] <= 255,
                    'invalid error histogram summary')
            passed = (metric['mae_byte'] <= 1 and metric['p99_byte'] <= 4
                      and metric['max_byte'] <= 16)
            require(metric['pass'] == passed, 'incorrect pass label')
        s['all_regions_pass'] = all(v['pass'] for v in m.values() if isinstance(v, dict))
    return {'header': header, 'cases': records}


def timing_summary(dataset):
    header = dataset['header']
    candidate = next(k for k, v in CANDIDATES.items() if v == header['candidate'])
    require(header['build'] == 'release', 'timing must use a release build')
    require((header['cold'], header['warm'], header['dpr'], header['format']) ==
            (1, 30, 1, 'Rgba8Unorm'), 'timing configuration changed')
    require(header['order'] == 'alternating per frame', 'pair order changed')
    groups = defaultdict(list)
    for sample in dataset['records']:
        groups[key(sample) + (sample['algorithm'],)].append(sample)
    expected = {k + (algorithm,) for k in expected_timing() for algorithm in ['full', candidate]}
    require(set(groups) == expected, 'timing matrix incomplete')
    summaries = {}
    for k, samples in groups.items():
        require([s['frame'] for s in samples] == list(range(31)), 'missing/duplicate frames')
        for s in samples:
            require(s['phase'] == ('cold' if s['frame'] == 0 else 'warm'), 'phase mismatch')
            require(s['order'] == (int(s['algorithm'] == candidate) - s['frame']) % 2,
                    'non-alternating sample order')
            require(s['end_tick'] > s['begin_tick'], 'invalid GPU timestamp interval')
            actual_ms = (s['end_tick'] - s['begin_tick']) * header['period_ns'] / 1e6
            require(math.isclose(actual_ms, s['gpu_ms'], abs_tol=1e-8), 'timestamp conversion error')
            for metric in ['gpu_ms', 'cpu_encode_ms', 'submit_wait_ms', 'setup_ms']:
                require(math.isfinite(s[metric]) and s[metric] >= 0, 'invalid timing')
            w, h = s['width'], s['height']
            scratch = (math.ceil(w / 2) * math.ceil(h / 2) * 12 + 4
                       if s['algorithm'] == 'half' else w * h * 4)
            require(s['scratch_bytes'] == scratch,
                    'scratch accounting mismatch')
        summary = {k: samples[0][k] for k in ['width', 'height', 'content', 'radius', 'layout', 'algorithm', 'scratch_bytes', 'setup_ms']}
        for metric in ['gpu_ms', 'cpu_encode_ms', 'submit_wait_ms']:
            summary[metric] = {'cold': samples[0][metric], **stats([s[metric] for s in samples[1:]])}
        summaries[k] = summary
    comparisons = []
    for k in sorted(expected_timing()):
        full, half = [summaries[k + (a,)] for a in ['full', candidate]]
        paired = [h['gpu_ms'] / f['gpu_ms'] for f, h in
                  zip(groups[k + ('full',)][1:], groups[k + (candidate,)][1:])]
        ratio = {m: half['gpu_ms'][m] / full['gpu_ms'][m] for m in ['median', 'p95']}
        comparisons.append({**dict(zip(['width', 'height', 'content', 'radius', 'layout'], k)),
                            f'gpu_{candidate}_over_full': ratio, 'paired_gpu_ratio': stats(paired),
                            'timing_pass': all(r <= 0.8 for r in ratio.values())})
    return {'header': header, 'cases': list(summaries.values()), 'comparisons': comparisons}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--candidate', choices=CANDIDATES, default='half',
                        help='candidate identity and artifact filename prefix')
    parser.add_argument('--from-raw', type=Path,
                        help='regenerate summaries directly from the saved gzip artifact')
    parser.add_argument('logs', nargs='*')
    args = parser.parse_args()
    if bool(args.logs) == bool(args.from_raw):
        parser.error('provide logs or --from-raw, exclusively')
    if args.from_raw:
        saved = json.loads(gzip.decompress(args.from_raw.read_bytes()))
        require(saved['schema'] == 'host-glass-downsample-250/1', 'raw schema changed')
        datasets = saved['datasets']
        require(bool(datasets), 'no saved data sets')
        for dataset in datasets:
            check_header(dataset['header'])
            require(all(r['type'] + '_header' == dataset['header']['type']
                        for r in dataset['records']), 'mixed saved experiment types')
    else:
        datasets = parse(args.logs)
    require(all(d['header']['candidate'] == CANDIDATES[args.candidate] for d in datasets),
            'mixed or incorrect candidate identity')
    raw = json.dumps({'schema': 'host-glass-downsample-250/1', 'datasets': datasets},
                     separators=(',', ':'), allow_nan=False).encode() + b'\n'
    summary = {'schema': 'host-glass-downsample-250/1',
               'raw_sha256': hashlib.sha256(raw).hexdigest(),
               'quality_limit': 'Every covered/edge/interior/overlap/alpha region: MAE <= 1 byte, p99 <= 4, max <= 16; outside exact',
               'timing_limit': 'At least 20% lower warm GPU median AND p95 in every applicable run/content/layout; no control subtraction',
               'quality': [], 'timing': []}
    for dataset in datasets:
        if dataset['header']['type'] == 'quality_header':
            summary['quality'].append(quality_summary(dataset))
        else:
            summary['timing'].append(timing_summary(dataset))
    args.output.mkdir(parents=True, exist_ok=True)
    prefix = 'downsample' if args.candidate == 'half' else args.candidate
    (args.output / f'{prefix}-raw.json.gz').write_bytes(gzip.compress(raw, mtime=0))
    (args.output / f'{prefix}-summary.json').write_text(json.dumps(summary, indent=2, allow_nan=False) + '\n')
    print(f"Validated {len(summary['quality'])} quality and {len(summary['timing'])} timing data sets")


if __name__ == '__main__':
    main()
