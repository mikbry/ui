"""Check the ordinary WgpuApp validation selectors without compiling the workspace."""

import json
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[3]
STUDIES = ROOT / "docs/studies"


class BitmapSelectorTests(unittest.TestCase):
    def test_native_matrix(self):
        matrix = dict(runpy.run_path(str(Path(__file__).with_name("validate.py")))["matrix"]())
        for verb in ("test", "clippy"):
            command = matrix["wgpu-no-default-" + verb]
            self.assertIn("--locked", command)
            self.assertEqual(command[:8], ["cargo", verb, "--offline", "-p", "mikui-wgpu",
                                           "--no-default-features", "--features", "winit"])

    def test_glass_replay_only_updates_ordinary_bitmap_gates(self):
        study = STUDIES / "embedded-glass-250"
        previous = json.loads((study / "historical-22d95593/host-region-validation.json").read_text())
        validator = runpy.run_path(str(study / "validate-reconciled.py"))
        plan = validator["normal_plan"](study)
        self.assertEqual(len(plan), 64)
        for (name, command), row in zip(plan, previous["checks"][10:74]):
            self.assertEqual(name, row["name"])
            expected = row["commands"][0]
            if name in ("wgpu-bitmap-test", "wgpu-bitmap-build", "wgpu-bitmap-clippy"):
                expected = expected[:6] + ["--features", "winit"] + expected[6:]
            self.assertEqual(command, expected, name)

    def precision_commands(self, root, *args):
        script = STUDIES / "precision-464/validate-embedded.py"
        with patch.object(Path, "cwd", return_value=root), patch("builtins.print"), \
                patch.object(sys, "argv", [str(script), *args]), \
                patch("subprocess.check_output", return_value="cargo"), \
                patch("subprocess.run") as run, self.assertRaises(SystemExit) as result:
            run.return_value.returncode = 0
            runpy.run_path(str(script))
        self.assertEqual(result.exception.code, 0)
        return [call.args[0] for call in run.call_args_list if "mikui-wgpu" in call.args[0]]

    def test_precision_retry_restores_only_the_ordinary_bitmap_rows(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            commands = self.precision_commands(root)
            bitmap = [cmd for cmd in commands if "--no-default-features" in cmd
                      and "--target" not in cmd and "gpu-tests" not in cmd]
            self.assertEqual([cmd[1] for cmd in bitmap], ["test", "build", "clippy"])
            for cmd in bitmap:
                self.assertEqual(cmd[6:8], ["--features", "winit"])

            # Simulate a failed run saved before winit became optional.
            old = [cmd[:6] + cmd[8:] if cmd in bitmap else cmd for cmd in commands]
            manifest = root / "target/precision-464/embedded/validation/manifest.json"
            manifest.write_text(json.dumps({"checks": [{"command": cmd, "status": 1} for cmd in old]}))
            self.assertEqual(self.precision_commands(root, "--retry-failed"), commands)
