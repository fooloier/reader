import json
import os
import pathlib
import select
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

from support import ROOT, ARTIFACTS

TOOLS = ("sway", "swaymsg", "grim", "xkbcli", "wl-copy", "wl-paste", "magick", "tesseract")


def check_environment():
    if not sys.platform.startswith("linux"):
        raise RuntimeError("桌面测试需要 Linux Wayland")
    missing = [tool for tool in TOOLS if not shutil.which(tool)]
    if missing:
        raise RuntimeError(f"缺少 Wayland 桌面测试工具 {', '.join(missing)}")
    languages = subprocess.check_output(["tesseract", "--list-langs"], text=True, timeout=5)
    if "eng" not in languages.splitlines():
        raise RuntimeError("缺少 Tesseract 英文数据 eng")


class WaylandDesktop(unittest.TestCase):
    @staticmethod
    def stop(process):
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(5)

    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="reader-desktop-")
        self.addCleanup(temporary.cleanup)
        self.root = pathlib.Path(temporary.name)
        self.env = os.environ.copy()
        for variable in ("DISPLAY", "GDK_BACKEND", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "SWAYSOCK", "I3SOCK"):
            self.env.pop(variable, None)
        for kind in ("DATA", "CONFIG", "CACHE", "STATE"):
            self.env[f"XDG_{kind}_HOME"] = str(self.root / kind.lower())
        runtime = self.root / "runtime"
        runtime.mkdir(mode=0o700)
        self.env.update(
            XDG_RUNTIME_DIR=str(runtime), XDG_SESSION_TYPE="wayland",
            GSK_RENDERER="cairo", GDK_SCALE="1", GDK_DPI_SCALE="1", GTK_USE_PORTAL="0",
            GIO_USE_VFS="local", GSETTINGS_BACKEND="memory", DBUS_SESSION_BUS_ADDRESS=f"unix:path={runtime}/no-bus",
        )
        ARTIFACTS.mkdir(parents=True, exist_ok=True)
        self.prefix = self._testMethodName
        self.screenshots = os.environ.get("READER_TEST_SCREENSHOTS") != "0"
        self.width, self.height = 1100, 800
        config = self.root / "sway.conf"
        config.write_text(f"xwayland disable\nswaybg_command -\ndefault_border none\noutput * mode {self.width}x{self.height}\n")
        with (ARTIFACTS / f"{self.prefix}-sway.log").open("w") as log:
            server = subprocess.Popen(["sway", "-c", config], stdout=log, stderr=subprocess.STDOUT,
                                      env=dict(self.env, WLR_BACKENDS="headless", WLR_RENDERER="pixman"))
        self.addCleanup(self.stop, server)
        deadline = time.monotonic() + 5
        while True:
            display = next((p for p in runtime.glob("wayland-*") if p.is_socket()), None)
            ipc = next(runtime.glob("sway-ipc.*.sock"), None)
            if display and ipc:
                break
            if server.poll() is not None or time.monotonic() >= deadline:
                self.fail("无法启动隔离的 Sway，请检查 sway.log")
            time.sleep(.02)
        self.env.update(WAYLAND_DISPLAY=display.name, SWAYSOCK=str(ipc))
        keymap = self.root / "keymap"
        keymap.write_bytes(self.run_command("xkbcli", "compile-keymap", "--layout", "us").stdout + b"\0")
        self.input_process = subprocess.Popen(
            [ROOT / "target/debug/examples/reader-input", keymap], env=self.env,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
        )
        self.addCleanup(self.input_process.stdout.close)
        self.addCleanup(self.input_process.stdin.close)
        self.addCleanup(self.stop, self.input_process)
        self.move(600, 480)

    def run_command(self, *args, **kwargs):
        return subprocess.run(args, check=True, timeout=8, cwd=ROOT, env=self.env, capture_output=True, **kwargs)

    def start(self, label):
        path = ARTIFACTS / f"{self.prefix}-{label}.log"
        with path.open("w") as log:
            self.process = subprocess.Popen([ROOT / "target/debug/reader"], env=self.env, cwd=ROOT,
                                            stdout=log, stderr=subprocess.STDOUT)
        self.addCleanup(self.stop, self.process)
        self.wait_window("Reader 阅读器")
        time.sleep(.25)

    def wait_window(self, title):
        deadline = time.monotonic() + 8
        while self.process.poll() is None and time.monotonic() < deadline:
            tree = json.loads(self.run_command("swaymsg", "-t", "get_tree", "-r").stdout)
            nodes = [tree]
            while nodes:
                node = nodes.pop()
                if node["focused"] and node["name"] == title and node.get("shell") == "xdg_shell":
                    return
                nodes.extend(node["nodes"] + node["floating_nodes"])
            time.sleep(.05)
        (ARTIFACTS / f"{self.prefix}-window.png").write_bytes(self.image())
        self.fail(f"未找到获得焦点的 Wayland 窗口 {title}")

    def resize(self, width, height):
        self.run_command("swaymsg", f"output * mode {width}x{height}")
        self.width, self.height = width, height

    def send_input(self, command):
        print(command, file=self.input_process.stdin, flush=True)
        if not select.select([self.input_process.stdout], [], [], 2)[0] or self.input_process.stdout.readline() != "ok\n":
            self.fail(f"Wayland 输入失败 {command}")

    def move(self, x, y):
        self.send_input(f"move {x} {y} {self.width} {self.height}")

    def wheel(self, steps=1, *, ctrl=False):
        self.send_input(f"wheel {steps} {4 if ctrl else 0}")

    def click(self, x, y, *, right=False):
        self.move(x, y)
        button = 273 if right else 272
        self.send_input(f"press {button}")
        self.send_input(f"release {button}")
        time.sleep(.1)

    def drag(self, x, y, end_x, end_y):
        self.move(x, y)
        self.send_input("press 272")
        time.sleep(.08)
        self.move(end_x, end_y)
        time.sleep(.14)
        self.send_input("release 272")
        time.sleep(.1)

    def key(self, *keys):
        codes = {"Escape": 1, "Tab": 15, "q": 16, "w": 17, "t": 20, "o": 24, "Return": 28, "a": 30,
                 "l": 38, "c": 46, "v": 47, "comma": 51, "space": 57, "Right": 106, "Down": 108}
        for key in keys:
            *mods, name = key.split("+")
            modifiers = sum({"shift": 1, "ctrl": 4}[mod] for mod in mods)
            self.send_input(f"key {codes[name]} {modifiers}")
            time.sleep(.06)

    def image(self, crop=None):
        args = []
        if crop:
            size, x, y = crop.split("+")
            args = ["-g", f"{x},{y} {size}"]
        return self.run_command("grim", "-l", "1", *args, "-").stdout

    def clipboard(self):
        return self.run_command("wl-paste", "--no-newline", text=True).stdout.strip()

    def quit(self, window_close=False):
        if window_close:
            self.close_window()
        else:
            self.key("ctrl+q")
        self.assertEqual(self.process.wait(8), 0)

    def close_window(self):
        self.run_command("swaymsg", f"[pid={self.process.pid}] kill")

    def paste(self, value):
        subprocess.run(["wl-copy", "--", value], env=self.env, check=True, timeout=3,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.key("ctrl+v")

    def select_path(self, title, path):
        self.wait_window(title)
        self.key("ctrl+l")
        time.sleep(.2)
        self.key("ctrl+a")
        self.paste(str(path))
        time.sleep(.25)
        self.capture("typed")
        self.key("Return")
        self.wait_window("Reader 阅读器")
