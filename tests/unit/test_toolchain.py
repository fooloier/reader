import json
import tomllib
import unittest

from support import ROOT


class ToolchainTests(unittest.TestCase):
    def test_nsh_cli_matches_locked_core(self):
        packages = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]
        core = next(package for package in packages if package["name"] == "nsh-core")
        tools = tomllib.loads((ROOT / "mise.toml").read_text())["tools"]
        self.assertEqual(tools["github:longbridge/nsh"], core["version"])

    def test_nsh_initial_window_matches_desktop_viewport(self):
        manifest = json.loads((ROOT / "nsh.json").read_text())
        self.assertEqual(manifest.get("window", {}).get("defaultSize"), {"width": 1100, "height": 800})
