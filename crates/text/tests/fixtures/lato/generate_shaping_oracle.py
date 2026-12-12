"""Regenerate the independent C++ HarfBuzz oracle; requires hb-shape 11.2.1.

Run from any directory: python3 crates/text/tests/fixtures/lato/generate_shaping_oracle.py
No HarfRust or mikui code participates in expected-output generation.
"""
import hashlib
import json
from pathlib import Path
import subprocess

SOURCE = "éffi fi fl q\u0301 é\u0301 e\u0301 "
HERE = Path(__file__).resolve().parent
assert subprocess.check_output(["hb-shape", "--version"], text=True).splitlines()[0] == "hb-shape (HarfBuzz) 11.2.1"
for style in ("Regular", "Medium", "Bold", "Italic"):
    font = HERE / f"Lato-{style}.ttf"
    args = ["hb-shape", "--shapers=ot", "--direction=ltr", "--script=Latn",
            "--language=und", "--cluster-level=0", "--utf8-clusters", "--bot", "--eot",
            "--no-glyph-names", "--output-format=json", str(font), SOURCE]
    glyphs = json.loads(subprocess.check_output(args, text=True))
    lines = ["# HarfBuzz 11.2.1; font units; y up; " + hashlib.sha256(font.read_bytes()).hexdigest(),
             "# source=" + json.dumps(SOURCE, ensure_ascii=True),
             "# glyph_id cluster_byte x_advance y_advance x_offset y_offset"]
    lines += [" ".join(str(g[key]) for key in ("g", "cl", "ax", "ay", "dx", "dy")) for g in glyphs]
    font.with_suffix(".shaping.txt").write_text("\n".join(lines) + "\n")
