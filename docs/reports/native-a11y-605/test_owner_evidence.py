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
        self.focused_sources = {
            "crates/wgpu/tests/a11y_host/owner_adapter.rs": "adapter",
            "crates/wgpu/tests/a11y_host/owner_adapter_cases.rs": "pilot",
            "crates/wgpu/tests/a11y_host/owner_notifications.rs": "post",
            "crates/wgpu/tests/a11y_host/owner_observer.rs": "observe",
            "crates/wgpu/tests/a11y_host/owner_reentry_cases.rs": "reentry",
            "crates/a11y/tests/appkit_node/audit.py": "audit",
            "crates/a11y/tests/appkit_node/observer_audit.h": "callback",
            "crates/a11y/tests/appkit_node/runtime_audit.m": "runtime",
            "crates/wgpu/tests/a11y_host/new_case.rs": "new validator input",
        }
        for name, content in self.focused_sources.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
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
        hashes = {name: hashlib.sha256(content.encode()).hexdigest()
                  for name, content in self.focused_sources.items()}
        (self.run_dir / "evidence.json").write_text(json.dumps({"sources_sha256": hashes}))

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

    def test_clean_checkout_hashes_all_focused_sources(self):
        self.assertEqual(self.git("status", "--porcelain"), "")
        result = self.summarize()
        self.assertEqual(result.returncode, 0, result.stderr)
        output = self.root / "target/605-owner/owner-evidence.json"
        hashes = json.loads(output.read_text())["sources_sha256"]
        for name, content in self.focused_sources.items():
            with self.subTest(source=name):
                self.assertEqual(hashes[name], hashlib.sha256(content.encode()).hexdigest())
        self.assertIn("crates/a11y/src/native.rs", hashes)

    def test_focused_sources_use_current_bytes_and_skip_deletions(self):
        adapter = "crates/wgpu/tests/a11y_host/owner_adapter.rs"
        retired = "crates/wgpu/tests/a11y_host/new_case.rs"
        (self.root / adapter).write_text("updated")
        self.commit("update adapter after validation")
        (self.root / retired).unlink()
        result = self.summarize()
        self.assertEqual(result.returncode, 0, result.stderr)
        output = self.root / "target/605-owner/owner-evidence.json"
        hashes = json.loads(output.read_text())["sources_sha256"]
        self.assertEqual(hashes[adapter], hashlib.sha256(b"updated").hexdigest())
        self.assertNotIn(retired, hashes)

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
