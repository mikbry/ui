"""Run with python3 -m unittest discover -s docs/reports/native-a11y-605."""

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


class OwnerEvidenceTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.report = self.root / "docs/reports/native-a11y-605"
        self.report.mkdir(parents=True)
        self.script = self.report / "owner-evidence.py"
        shutil.copyfile(Path(__file__).with_name(self.script.name), self.script)
        (self.root / ".gitignore").write_text("target/\n")
        for name in ("Cargo.toml", "Cargo.lock", "crates/wgpu/tests/a11y_host/geometry.rs",
                     "crates/a11y/src/native.rs", "crates/a11y/tests/appkit_node/ffi.rs",
                     "crates/wgpu/src/walker/frames.rs"):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.touch()
        self.dump = self.report / "validation.json"
        self.dump.write_text("{}")
        self.git("init", "-q")
        self.commit("baseline")

        self.run_dir = self.root / "target/run"
        (self.run_dir / "abi").mkdir(parents=True)
        (self.run_dir / "abi/abi.json").write_text(json.dumps(
            {"sdk_settings": "test", "methods": {}, "headers_sha256": {}}))
        (self.run_dir / "results.json").write_text("[]")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.root, text=True).strip()

    def commit(self, message):
        self.git("add", ".")
        self.git("-c", "user.name=Test", "-c", "user.email=test@example.org",
                 "commit", "-qm", message, "--no-gpg-sign")

    def summarize(self, *args):
        return subprocess.run([sys.executable, self.script, "--focused", self.run_dir,
                               "--workspace", self.run_dir, *args],
                              cwd=self.run_dir, capture_output=True, text=True)

    def test_cleaned_tree_uses_current_sources(self):
        self.dump.unlink()
        source = self.report / "sample.rs"
        source.write_text("fn main() {}")
        result = self.summarize()
        self.assertEqual(result.returncode, 0, result.stderr)
        output = self.root / "target/605-owner/owner-evidence.json"
        evidence = json.loads(output.read_text())
        self.assertEqual(evidence["base"], self.git("rev-parse", "HEAD"))
        hashes = evidence["sources_sha256"]
        self.assertNotIn(str(self.dump.relative_to(self.root)), hashes)
        self.assertEqual(hashes[str(source.relative_to(self.root))],
                         hashlib.sha256(source.read_bytes()).hexdigest())

    def test_protected_deletion_still_fails(self):
        (self.root / "Cargo.toml").unlink()
        result = self.summarize()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Cargo.toml", result.stderr)

    def test_explicit_base_after_cleanup(self):
        base = self.git("rev-parse", "HEAD")
        self.dump.unlink()
        self.commit("remove generated report")
        output = self.root / "summary.json"
        output.write_text("{}")
        result = self.summarize("--base", base, "--out", output)
        self.assertEqual(result.returncode, 0, result.stderr)
        evidence = json.loads(output.read_text())
        self.assertEqual(evidence["base"], base)
        self.assertNotIn(output.name, evidence["sources_sha256"])
        self.assertNotIn(str(self.dump.relative_to(self.root)), evidence["sources_sha256"])


if __name__ == "__main__":
    unittest.main()
