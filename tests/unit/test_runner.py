import subprocess
import sys
import unittest

from support import ROOT


class RunnerTests(unittest.TestCase):
    def test_selects_related_cases_across_layers(self):
        result = subprocess.run(
            [sys.executable, "tests/run.py", "--list", "-k", "reading_wheel", "-k", "nsh_cli_matches"],
            cwd=ROOT, capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(result.stdout.splitlines()), 2)
        self.assertIn("test_reading_wheel_moves_through_intermediate_positions", result.stdout)
        self.assertIn("test_nsh_cli_matches_locked_core", result.stdout)

    def test_no_match_fails_instead_of_passing_an_empty_suite(self):
        result = subprocess.run(
            [sys.executable, "tests/run.py", "ui", "--skip-build", "-k", "no_such_reader_test"],
            cwd=ROOT, capture_output=True, text=True,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("没有匹配的测试", result.stderr)
