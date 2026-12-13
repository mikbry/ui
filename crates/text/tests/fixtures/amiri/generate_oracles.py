"""Independent ICU 76.1 UBA + C++ HarfBuzz 11.2.1 shaping expectations.

Run with python3 from any directory. No mikui, unicode-bidi or HarfRust code
participates. All sources are BMP, so ICU UTF-16 indices equal scalar indices.
"""
import ctypes as c
import ctypes.util
import hashlib
import json
from pathlib import Path
import subprocess
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
FONT = HERE / 'Amiri-Regular.ttf'
assert subprocess.check_output(['hb-shape', '--version'], text=True).splitlines()[0] == 'hb-shape (HarfBuzz) 11.2.1'
library = c.CDLL(ctypes.util.find_library('icucore') or ctypes.util.find_library('icuuc'))
# ICU's public symbols may be version-suffixed on non-Apple builds.
icu = SimpleNamespace(**{
    name: getattr(library, name, None) or getattr(library, name + '_76')
    for name in ['u_getVersion', 'ubidi_open', 'ubidi_setPara', 'ubidi_getLevelAt',
                 'ubidi_getVisualMap', 'ubidi_close']
})
version = (c.c_uint8 * 4)()
icu.u_getVersion(version)
assert list(version) == [76, 1, 0, 0]
icu.ubidi_open.restype = c.c_void_p
icu.ubidi_setPara.argtypes = [c.c_void_p, c.POINTER(c.c_uint16), c.c_int32, c.c_uint8, c.c_void_p, c.POINTER(c.c_int32)]
icu.ubidi_getLevelAt.argtypes = [c.c_void_p, c.c_int32]
icu.ubidi_getLevelAt.restype = c.c_uint8
icu.ubidi_getVisualMap.argtypes = [c.c_void_p, c.POINTER(c.c_int32), c.POINTER(c.c_int32)]
icu.ubidi_close.argtypes = [c.c_void_p]

# Explicit runs for two hand-itemized, single-paragraph fixtures. Their
# ordering is independently checked by ICU below. Offsets are original bytes.
cases = [
    ('mixed', [('éffi (', 'ltr', 'Latn'), ('سَلَام', 'rtl', 'Arab'), (') ', 'ltr', 'Latn'), ('12', 'ltr', 'Latn'), (' z', 'ltr', 'Latn')], [0, 1, 2, 3, 4]),
    ('mirrored', [('س(ب) ', 'rtl', 'Arab'), ('12', 'ltr', 'Latn'), (' ', 'rtl', 'Latn'), ('z', 'ltr', 'Latn')], [3, 2, 1, 0]),
]
for name, segments, order in cases:
    source = ''.join(s for s, _, _ in segments)
    rows = []
    offset = 0
    for text, direction, script in segments:
        args = ['hb-shape', '--shapers=ot', '--direction=' + direction, '--script=' + script,
                '--language=und', '--cluster-level=0', '--utf8-clusters', '--bot', '--eot',
                '--no-glyph-names', '--output-format=json', str(FONT), text]
        glyphs = json.loads(subprocess.check_output(args, text=True))
        rows.append([' '.join(str(g[k] + (offset if k == 'cl' else 0))
                             for k in ('g', 'cl', 'ax', 'ay', 'dx', 'dy')) for g in glyphs])
        offset += len(text.encode())
    lines = ['# HarfBuzz 11.2.1; font units; y up; sha256=' + hashlib.sha256(FONT.read_bytes()).hexdigest(),
             '# source=' + json.dumps(source, ensure_ascii=True),
             '# glyph_id original_cluster_byte x_advance y_advance x_offset y_offset']
    lines += [row for i in order for row in rows[i]]
    (HERE / (name + '.shaping.txt')).write_text('\n'.join(lines) + '\n')

sources = [
    'éffi (سَلَام) 12 z', 'س(ب) 12 z',
    'a\u2067ب\u2066c 12\u2069ت\u2069 z',  # nested isolates
    'a\u202bب\u202ac\u202cت\u202c z',      # nested embeddings
    'ب (a) 12!  ', 'a \u2068ب 12\u2069 z',  # neutrals, first-strong isolate
    'a\u202e(b12)\u202c z',                 # override + mirroring
    'a\u2069 ب\u202c z',                    # unmatched closing controls
    'a \u2067ب',                            # unclosed isolate
    'ب\u061c 12 z', 'a\u200f 12 ب',
]
lines = ['# ICU 76.1 (Unicode 16); mode|source scalars hex|levels per scalar|visual scalar indices',
         '# X9 controls and isolate controls retain slots but never paint.']
for source in sources:
    for mode, base in [('auto', 254), ('ltr', 0), ('rtl', 1)]:
        data = source.encode('utf-16-le')
        units = (c.c_uint16 * (len(data) // 2)).from_buffer_copy(data)
        assert len(units) == len(source)
        bidi = icu.ubidi_open()
        error = c.c_int32(0)
        icu.ubidi_setPara(bidi, units, len(units), base, None, c.byref(error))
        visual = (c.c_int32 * len(units))()
        icu.ubidi_getVisualMap(bidi, visual, c.byref(error))
        assert error.value == 0
        levels = [icu.ubidi_getLevelAt(bidi, i) for i in range(len(units))]
        lines.append('|'.join([mode, ' '.join(f'{ord(ch):04x}' for ch in source),
                               ' '.join(map(str, levels)), ' '.join(map(str, visual))]))
        icu.ubidi_close(bidi)
(HERE / 'bidi.txt').write_text('\n'.join(lines) + '\n')
