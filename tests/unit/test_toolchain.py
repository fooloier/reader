import tomllib
import unittest

from support import ROOT


class ToolchainTests(unittest.TestCase):
    def test_nsh_cli_matches_locked_core(self):
        packages = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]
        core = next(package for package in packages if package["name"] == "nsh-core")
        tools = tomllib.loads((ROOT / "mise.toml").read_text())["tools"]
        self.assertEqual(tools["github:longbridge/nsh"], core["version"])
