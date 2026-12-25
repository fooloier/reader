import json
import subprocess
from support import ROOT, RuntimeCase, rust_test_count


class DomainTests(RuntimeCase):
    def test_runtime_parser_rules(self):
        result = subprocess.run(["cargo", "test", "--locked", "-p", "reader-runtime", "--lib"], cwd=ROOT, capture_output=True, text=True, timeout=120)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rust_test_count(result.stdout), 16)

    def test_core_builds_and_tests_independently(self):
        result = subprocess.run(["cargo", "test", "--locked", "-p", "reader-core"], cwd=ROOT, capture_output=True, text=True, timeout=120)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(rust_test_count(result.stdout), 2)

    def test_absolute_xdg_and_defaults(self):
        self.env.update(XDG_CONFIG_HOME="relative", XDG_CACHE_HOME="")
        driver = [ROOT / "target/debug/reader-driver", "--native"]
        result = subprocess.run(driver, input='{"op":"paths"}\n', env=self.env, text=True, capture_output=True, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["value"], {
            "data": str(self.root / "xdg_data_home/reader"),
            "config": str(self.root / "home/.config/reader"),
            "cache": str(self.root / "home/.cache/reader"),
            "state": str(self.root / "xdg_state_home/reader"),
        })
        self.env["HOME"] = "relative"
        result = subprocess.run(driver, input="", env=self.env, text=True, capture_output=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("用户主目录必须为绝对路径", result.stderr)
