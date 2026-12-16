import ctypes
import http.server
import itertools
import json
import os
import pathlib
import queue
import select
import shutil
import subprocess
import tempfile
import threading
import time
import unittest

from support import ROOT, ARTIFACTS, epub, pdf


class Desktop(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not all(shutil.which(tool) for tool in ("Xvfb", "xdotool", "xclip", "import", "tesseract")):
            raise RuntimeError("需要 Xvfb、xdotool、xclip、ImageMagick 和 Tesseract")
        read, write = os.pipe()
        server = subprocess.Popen(["Xvfb", "-displayfd", str(write), "-screen", "0", "1280x960x24", "-nolisten", "tcp"],
                                  pass_fds=(write,), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        os.close(write)
        cls.addClassCleanup(cls.stop, server)
        with os.fdopen(read, "rb") as output:
            if not select.select([output], [], [], 5)[0]:
                raise RuntimeError("Xvfb 启动超时")
            display = output.readline().strip().decode()
        if not display:
            raise RuntimeError("Xvfb 未返回显示号")
        cls.display = ":" + display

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
        for variable in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XAUTHORITY"):
            self.env.pop(variable, None)
        for kind in ("DATA", "CONFIG", "CACHE", "STATE", "RUNTIME"):
            self.env[f"XDG_{kind}_DIR" if kind == "RUNTIME" else f"XDG_{kind}_HOME"] = str(self.root / kind.lower())
        (self.root / "runtime").mkdir(mode=0o700)
        self.env.update(
            DISPLAY=self.display, GDK_BACKEND="x11", GSK_RENDERER="cairo", GDK_SCALE="1", GDK_DPI_SCALE="1",
            GTK_USE_PORTAL="0", GIO_USE_VFS="local", GSETTINGS_BACKEND="memory",
            DBUS_SESSION_BUS_ADDRESS=f"unix:path={self.root}/runtime/no-bus",
        )
        ARTIFACTS.mkdir(parents=True, exist_ok=True)
        self.prefix = self._testMethodName
        self.screenshots = os.environ.get("READER_TEST_SCREENSHOTS") != "0"
        self.process = None

    def run_command(self, *args, **kwargs):
        return subprocess.run(args, check=True, timeout=8, cwd=ROOT, env=self.env, capture_output=True, **kwargs)

    def driver(self, *commands):
        payload = "".join(json.dumps(cmd) + "\n" for cmd in commands)
        result = self.run_command(str(ROOT / "target/debug/reader-driver"), "--native", input=payload, text=True)
        rows = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(rows), len(commands))
        self.assertTrue(all(item["ok"] for item in rows), rows)
        return [item["value"] for item in rows]

    def start(self, label):
        path = ARTIFACTS / f"{self.prefix}-{label}.log"
        with path.open("w") as log:
            self.process = subprocess.Popen([str(ROOT / "target/debug/reader")], env=self.env, cwd=ROOT,
                                            stdout=log, stderr=subprocess.STDOUT)
        self.addCleanup(self.stop, self.process)
        self.window = self.find_window("^Reader")
        self.x("windowfocus", self.window)
        time.sleep(.25)

    def x(self, *args):
        return self.run_command("xdotool", *map(str, args)).stdout

    def find_window(self, name):
        return self.x("search", "--sync", "--onlyvisible", "--name", name).decode().splitlines()[0]

    def click(self, x, y, button=1):
        self.x("mousemove", x, y, "click", button)

    def drag(self, x, y, end_x, end_y):
        self.x("mousemove", x, y, "mousedown", 1, "sleep", ".08", "mousemove", end_x, end_y, "sleep", ".14", "mouseup", 1)

    def key(self, *keys):
        self.x("key", *keys)

    def image(self, crop=None):
        args = ["-crop", crop] if crop else []
        return self.run_command("import", "-window", self.window, *args, "png:-").stdout

    def capture(self, name, *, required=False):
        if not self.screenshots and not required:
            return
        path = (ARTIFACTS if self.screenshots else self.root) / f"{self.prefix}-{name}.png"
        path.write_bytes(self.image())
        return path

    def wait_text(self, expected, crop=None, *, psm=6):
        deadline = time.monotonic() + 8
        while True:
            screen = self.image(crop)
            text = self.run_command("tesseract", "stdin", "stdout", "--psm", str(psm), input=screen).stdout.decode()
            if expected in text:
                return
            if self.process.poll() is not None or time.monotonic() >= deadline:
                (ARTIFACTS / f"{self.prefix}-unexpected.png").write_bytes(screen)
                self.fail(f"窗口未出现 {expected!r}，识别结果 {text!r}")
            time.sleep(.08)

    def wait_pdf_page(self, page):
        self.wait_text(f"Reader page {page} selectable text", crop="1100x220+0+90", psm=11)

    def wait_translate_button(self):
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            crop = self.run_command("import", "-window", self.window, "-crop", "30x18+469+168",
                                    "-colorspace", "gray", "-depth", "8", "gray:-").stdout
            if crop and min(crop) < 100:
                return
            time.sleep(.08)
        (ARTIFACTS / f"{self.prefix}-missing-translate-button.png").write_bytes(self.image())
        self.fail("松开 EPUB 选区后未显示翻译按钮")

    def clipboard(self):
        return self.run_command("xclip", "-selection", "clipboard", "-o", text=True).stdout.strip()

    def quit(self, window_close=False):
        if window_close:
            self.close_window()
        else:
            self.x("windowfocus", self.window)
            self.key("ctrl+q")
        self.assertEqual(self.process.wait(8), 0)

    def close_window(self):
        class ClientMessage(ctypes.Structure):
            _fields_ = [
                ("type", ctypes.c_int), ("serial", ctypes.c_ulong), ("send_event", ctypes.c_int),
                ("display", ctypes.c_void_p), ("window", ctypes.c_ulong), ("message_type", ctypes.c_ulong),
                ("format", ctypes.c_int), ("data", ctypes.c_long * 5),
            ]

        class Event(ctypes.Union):
            _fields_ = [("message", ClientMessage), ("pad", ctypes.c_long * 24)]

        xlib = ctypes.CDLL("libX11.so.6")
        xlib.XOpenDisplay.argtypes = [ctypes.c_char_p]
        xlib.XOpenDisplay.restype = ctypes.c_void_p
        xlib.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
        xlib.XInternAtom.restype = ctypes.c_ulong
        xlib.XSendEvent.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.POINTER(Event)]
        xlib.XCloseDisplay.argtypes = [ctypes.c_void_p]
        display = xlib.XOpenDisplay(self.display.encode())
        self.assertTrue(display)
        try:
            event = Event()
            event.message = ClientMessage(33, 0, 1, display, int(self.window),
                xlib.XInternAtom(display, b"WM_PROTOCOLS", 0), 32,
                (ctypes.c_long * 5)(xlib.XInternAtom(display, b"WM_DELETE_WINDOW", 0), 0, 0, 0, 0))
            self.assertNotEqual(xlib.XSendEvent(display, int(self.window), 0, 0, ctypes.byref(event)), 0)
        finally:
            xlib.XCloseDisplay(display)

    def select_path(self, title, path):
        dialog = self.find_window(title)
        self.x("windowfocus", dialog)
        self.key("ctrl+l")
        time.sleep(.2)
        subprocess.run(["xclip", "-selection", "clipboard", "-i"], input=os.fsencode(path),
                       env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=2)
        self.key("ctrl+a", "ctrl+v")
        self.x("sleep", ".25")
        if self.screenshots:
            (ARTIFACTS / f"{self.prefix}-typed.png").write_bytes(self.run_command("import", "-window", dialog, "png:-").stdout)
        self.key("Return")
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            result = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", title],
                                    env=self.env, capture_output=True, timeout=2)
            if result.returncode:
                self.x("windowfocus", self.window)
                return
            time.sleep(.1)
        screenshot = self.run_command("import", "-window", dialog, "png:-").stdout
        (ARTIFACTS / f"{self.prefix}-chooser.png").write_bytes(screenshot)
        self.fail(f"文件选择窗口未关闭 {title}")

    def prepare_books(self):
        source = self.root / "book.pdf"
        pdf(source, "Reader PDF", pages=12, page_height=330,
            bookmarks=[("Section One", 0), ("Section Three", 2)])
        electronic = self.root / "book.epub"
        epub(electronic, "Reader EPUB")
        imported, books, settings = self.driver(
            {"op": "import", "paths": [str(source), str(electronic)]}, {"op": "books"}, {"op": "settings"})
        self.assertTrue(all(row["status"] == "imported" for row in imported))
        ids = {book["format"]: book["id"] for book in books}
        settings["pdf"] = {"mode": "zoom", "value": 1.0}
        self.driver({"op": "settings", "value": settings})
        return ids

    def translation_server(self):
        received = queue.Queue()

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                received.put(data["messages"][0]["content"].split("\n\n", 1)[1])
                body = json.dumps({"choices": [{"finish_reason": "stop", "message": {"content": "Translation fixture"}}]}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.env["READER_TEST_TRANSLATION_ENDPOINT"] = f"http://127.0.0.1:{server.server_port}"
        self.env["NO_PROXY"] = "127.0.0.1"
        return received

    def test_book_tab_groups_its_close_button(self):
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["pdf"], ids["epub"]], "active": ids["pdf"]}})
        self.start("tabs")
        self.wait_pdf_page(1)
        self.key("Right")
        self.wait_pdf_page(2)
        strip = self.image("420x42+0+0")
        colors = self.run_command(
            "convert", "png:-", "-format", "%[pixel:p{90,10}] %[pixel:p{175,10}] %[pixel:p{0,10}]", "info:",
            input=strip,
        ).stdout.split()
        title, close, background = colors
        self.assertNotEqual(title, background)
        self.assertEqual(title, close)
        def close_visible(x):
            crop = self.image(f"14x14+{x - 7}+14")
            shades = self.run_command("convert", "png:-", "-format", "%k", "info:", input=crop).stdout
            return int(shades) > 1

        for x, expected in ((400, (False, False)), (100, (True, False)),
                            (175, (True, False)), (250, (False, True))):
            self.x("mousemove", x, 21, "sleep", ".1")
            with self.subTest(pointer=x):
                self.assertEqual((close_visible(175), close_visible(312)), expected)
        self.capture("hovered-tab")
        self.click(312, 21)
        self.wait_pdf_page(2)
        self.quit()
        workspace, = self.driver({"op": "workspace"})
        self.assertEqual(workspace, {"tabs": [ids["pdf"]], "active": ids["pdf"]})

    def test_pdf_cross_page_copy_translate_and_resume(self):
        ids = self.prepare_books()
        received = self.translation_server()
        background = {"format": "epub", "href": "/OPS/one.xhtml", "anchor": "p12"}
        self.driver(
            {"op": "workspace", "value": {"tabs": [ids["pdf"], ids["epub"]], "active": ids["pdf"]}},
            {"op": "position", "id": ids["epub"], "location": background},
        )
        self.start("initial")
        self.wait_pdf_page(1)
        self.capture("pdf")
        self.drag(288, 156, 625, 495)
        self.key("ctrl+c")
        source = self.clipboard()
        self.assertIn("Reader page 1", source)
        self.assertIn("Reader page 2", source)
        self.drag(625, 495, 288, 156)
        self.key("ctrl+c")
        self.assertEqual(self.clipboard(), source)
        self.key("ctrl+shift+t")
        self.assertEqual(received.get(timeout=8), source)
        self.wait_text("Translation fixture")
        self.capture("translation")
        self.click(485, 356)
        self.assertEqual(self.clipboard(), "Translation fixture")
        self.key("Escape", "Right")
        self.wait_pdf_page(2)
        self.click(100, 63)
        self.wait_text("Section Three", crop="310x140+0+90")
        self.click(76, 188)
        self.wait_pdf_page(3)
        self.click(412, 63)
        self.wait_pdf_page(3)
        self.capture("fit-page")
        self.quit(window_close=True)
        books, workspace, settings = self.driver({"op": "books"}, {"op": "workspace"}, {"op": "settings"})
        self.assertEqual(settings["pdf"], {"mode": "fit_page"})
        locations = {book["id"]: book["location"] for book in books}
        self.assertEqual(locations[ids["pdf"]]["page"], 2)
        self.assertEqual(locations[ids["epub"]], background)
        self.assertEqual(workspace, {"tabs": [ids["pdf"], ids["epub"]], "active": ids["pdf"]})
        self.start("restored-pdf")
        self.wait_pdf_page(3)
        self.capture("restored-pdf")
        self.quit()

    def test_reading_wheel_moves_through_intermediate_positions(self):
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["pdf"], ids["epub"]], "active": ids["pdf"]}})
        config = self.root / "config/gtk-4.0"
        config.mkdir(parents=True, exist_ok=True)
        (config / "settings.ini").write_text("[Settings]\ngtk-enable-animations=true\n")
        self.start("wheel")

        def body():
            return self.run_command("import", "-window", self.window, "-crop", "360x210+250+90",
                                    "-depth", "8", "gray:-").stdout

        for tab, text in ((110, "Reader page 1 selectable text"), (240, "Some bold and italic text.")):
            with self.subTest(book=text):
                self.click(tab, 21)
                self.wait_text(text)
                self.x("mousemove", 760, 400, "sleep", ".2")
                start = body()
                self.x("mousedown", 5, "mouseup", 5)
                deadline = time.monotonic() + .5
                middle = body()
                while middle == start and time.monotonic() < deadline:
                    middle = body()
                time.sleep(.3)
                end = body()
                self.capture(f"wheel-tab-{tab}")
                self.assertTrue(start != end and middle not in (start, end), "滚动一格时正文未经过中间位置")
                self.assertTrue(start[64 * 360:] == end[:-64 * 360], "滚轮一格应将正文上移 64 像素")
        self.quit()

    def test_scrolled_epub_text_cursor_stays_below_toolbar(self):
        class CursorImage(ctypes.Structure):
            _fields_ = [
                ("x", ctypes.c_short), ("y", ctypes.c_short),
                ("width", ctypes.c_ushort), ("height", ctypes.c_ushort),
                ("xhot", ctypes.c_ushort), ("yhot", ctypes.c_ushort),
                ("serial", ctypes.c_ulong), ("pixels", ctypes.POINTER(ctypes.c_ulong)),
                ("atom", ctypes.c_ulong), ("name", ctypes.c_char_p),
            ]

        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["epub"]], "active": ids["epub"]}})
        self.start("cursor")
        self.wait_text("Some bold and italic text.")
        xlib = ctypes.CDLL("libX11.so.6")
        fixes = ctypes.CDLL("libXfixes.so.3")
        xlib.XOpenDisplay.argtypes = [ctypes.c_char_p]
        xlib.XOpenDisplay.restype = ctypes.c_void_p
        display = ctypes.c_void_p(xlib.XOpenDisplay(self.display.encode()))
        self.assertTrue(display)
        self.addCleanup(xlib.XCloseDisplay, display)
        fixes.XFixesGetCursorImage.argtypes = [ctypes.c_void_p]
        fixes.XFixesGetCursorImage.restype = ctypes.POINTER(CursorImage)

        def cursor_at(y):
            self.x("mousemove", 340, y, "sleep", ".08")
            cursor = fixes.XFixesGetCursorImage(display)
            self.assertTrue(cursor)
            try:
                return cursor.contents.name
            finally:
                xlib.XFree(cursor)

        self.assertEqual(cursor_at(150), b"text")
        self.x("mousemove", 340, 400, "click", "5", "sleep", ".5")
        for area, y in (("toolbar", 60), ("tabs", 20)):
            with self.subTest(area=area):
                self.assertNotEqual(cursor_at(y), b"text")
        self.quit()

    def test_epub_anchor_reflow_and_copy(self):
        ids = self.prepare_books()
        received = self.translation_server()
        self.driver({"op": "workspace", "value": {"tabs": [ids["epub"]], "active": ids["epub"]}})
        self.start("initial")
        self.wait_text("Some bold and italic text.")
        self.capture("epub")
        self.drag(213, 103, 447, 152)
        self.key("ctrl+c")
        selected = self.clipboard()
        self.assertIn("第一章", selected)
        self.assertIn("Some bold and italic text", selected)
        self.wait_translate_button()
        self.click(480, 175)
        self.assertEqual(received.get(timeout=8), selected)
        self.wait_text("Translation fixture")
        self.capture("epub-translation")
        self.key("Escape")
        self.click(100, 63)
        time.sleep(.25)
        self.click(58, 152)
        self.wait_text("Paragraph 30.")
        self.key("ctrl+comma")
        time.sleep(.25)
        self.capture("settings")
        self.click(1067, 348)
        time.sleep(.3)
        self.capture("larger-type")
        self.key("Escape")
        self.wait_text("Paragraph 30.")
        self.quit()
        books, settings = self.driver({"op": "books"}, {"op": "settings"})
        self.assertEqual(settings["epub"]["size"], 22.0)
        location = next(book["location"] for book in books if book["id"] == ids["epub"])
        self.assertEqual(location, {"format": "epub", "href": "/OPS/one.xhtml", "anchor": "p30"})
        self.start("restored-epub")
        self.wait_text("Paragraph 30.")
        self.capture("restored-epub")
        self.key("Right")
        self.wait_text("The end.")
        self.quit()

    def test_native_file_and_folder_import(self):
        first = self.root / "first.pdf"
        pdf(first, "First PDF")
        nested = self.root / "folder" / "nested"
        nested.mkdir(parents=True)
        second = nested / "second.epub"
        epub(second, "Second EPUB")
        originals = {path: path.read_bytes() for path in (first, second)}
        self.start("initial")
        self.click(28, 63)
        self.select_path("导入 PDF 或 EPUB", first)
        time.sleep(.6)
        self.capture("import-status")
        self.wait_text("First PDF")
        self.key("ctrl+shift+o")
        self.select_path("导入文件夹", nested.parent)
        self.wait_text("Second EPUB")
        self.capture("imported-shelf")
        self.click(100, 63)
        self.wait_text("Second EPUB")
        self.click(1034, 63)
        self.capture("dark-list")
        self.quit()
        books, settings = self.driver({"op": "books"}, {"op": "settings"})
        self.assertEqual([book["display_title"] for book in books], ["Second EPUB", "First PDF"])
        self.assertEqual(settings["shelf"], "list")
        self.assertEqual(settings["appearance"], "dark")
        self.assertEqual({path: path.read_bytes() for path in originals}, originals)

    def test_empty_shelf_import_and_keyboard_theme(self):
        book = self.root / "first.epub"
        epub(book, "Opening test")
        self.start("empty")
        self.capture("empty-shelf")
        self.click(550, 522)
        self.select_path("导入 PDF 或 EPUB", book)
        self.wait_text("Opening test")
        self.key("ctrl+comma")
        time.sleep(.4)
        self.key("Tab", "space")
        time.sleep(.3)
        self.capture("dark-settings")
        self.key("Escape")
        self.quit()
        settings, = self.driver({"op": "settings"})
        self.assertEqual(settings["appearance"], "dark")
        self.start("restored")
        self.wait_text("Opening test")
        self.capture("restored-dark")
        self.quit()

    def test_shelf_settings_dismiss_before_opening_book(self):
        ids = self.prepare_books()
        shelf = {"tabs": [ids["epub"]], "active": None}
        self.driver({"op": "workspace", "value": shelf})
        self.start("shelf")
        self.x("windowsize", self.window, 680, 800)
        self.x("mousemove", 610, 440, "sleep", ".25")

        def epub_cover():
            return self.run_command("import", "-window", self.window, "-crop", "190x180+250+120",
                                    "-depth", "8", "rgb:-").stdout

        before = epub_cover()
        for dismiss, point in (("cover", (120, 195)), ("tab", (110, 21)), ("escape", None)):
            self.key("ctrl+comma")
            time.sleep(.4)
            self.capture(dismiss)
            self.assertTrue(epub_cover() != before, "设置应覆盖部分书架")
            if point:
                self.click(*point)
                self.x("mousemove", 610, 440)
            else:
                self.key("Escape")
            time.sleep(.4)
            self.assertTrue(epub_cover() == before, f"{dismiss} 收起设置后应回到原书架")
        self.quit()
        saved, = self.driver({"op": "workspace"})
        self.assertEqual(saved, shelf)
        self.start("restored-shelf")
        self.click(120, 195)
        self.wait_text("Reader page 1 selectable text", psm=11)
        self.quit()

    def test_shelf_menu_rename_resize_and_delete(self):
        ids = self.prepare_books()
        self.start("initial")
        self.wait_text("Reader PDF")
        self.click(188, 392)
        time.sleep(.2)
        self.key("Return")
        time.sleep(.3)
        self.capture("rename")
        self.click(140, 65)
        self.key("ctrl+a")
        self.x("type", "--", "Retitled Book")
        self.key("Return")
        self.wait_text("Retitled Book")
        self.click(115, 325)
        self.wait_pdf_page(1)
        self.key("ctrl+w")
        self.wait_text("Retitled Book")
        self.click(100, 63)
        self.wait_text("Retitled Book", crop="340x52+96+128")
        before = self.capture("list-before-resize", required=True)
        self.drag(95, 104, 165, 104)
        time.sleep(.2)
        after = self.capture("list-after-resize", required=True)

        def title_left(image):
            rows = self.run_command("tesseract", str(image), "stdout", "--psm", "11", "tsv", text=True).stdout.splitlines()
            return next(int(row.split("\t")[6]) for row in rows if row.endswith("\tRetitled"))

        self.assertGreater(title_left(after), title_left(before) + 50)
        self.click(460, 205, button=3)
        time.sleep(.2)
        self.key("Down", "Return")
        self.wait_text("Reader EPUB", crop="240x103+0+42")
        self.capture("delete")
        self.click(1053, 102)
        time.sleep(.3)
        self.quit()
        books, = self.driver({"op": "books"})
        self.assertEqual([(book["id"], book["display_title"]) for book in books], [(ids["pdf"], "Retitled Book")])
        self.assertEqual(books[0]["metadata"]["title"], "Reader PDF")
        self.assertTrue((self.root / "book.epub").is_file())
        self.assertTrue((self.root / "book.pdf").is_file())

    def test_chinese_title_renders_all_three_strokes_at_medium_weight(self):
        family = "Noto Sans CJK SC"
        face = self.run_command("fc-match", "-f", "%{family[0]} %{style[0]}", f"{family}:style=Medium")
        if face.stdout.decode() != f"{family} Medium":
            self.skipTest(f"需要 {family} Medium 字体以比较笔画")
        gtk = pathlib.Path(self.env["XDG_CONFIG_HOME"]) / "gtk-4.0"
        gtk.mkdir(parents=True)
        (gtk / "settings.ini").write_text(f"[Settings]\ngtk-font-name={family} 11\n")
        book = self.root / "three.epub"
        epub(book, "三")
        _, settings = self.driver({"op": "import", "paths": [str(book)]}, {"op": "settings"})
        settings.update(shelf="list", appearance="light")
        self.driver({"op": "settings", "value": settings})
        self.start("three-strokes")
        self.wait_text("2021")
        title = self.image("40x32+98+138")

        def strokes(*args, **kwargs):
            rows = self.run_command(
                "convert", *args, "+repage", "-background", "white", "-gravity", "center", "-extent", "48x32",
                "-colorspace", "gray", "-negate", "-scale", "1x32!", "-depth", "8", "gray:-", **kwargs,
            ).stdout
            return [sum(band) for ink, band in itertools.groupby(rows, bool) if ink]

        paper = self.run_command(
            "convert", "png:-", "-colorspace", "gray", "-format", "%[fx:100*p{0,0}.r]", "info:", input=title,
        ).stdout.decode()
        actual = strokes("png:-", "-colorspace", "gray", "-level", f"0%,{paper}%", input=title)
        regular, medium = [
            strokes("-density", "72", "-background", "white", "-fill", "#0a0a0a",
                    f"pango:<span font_desc='{family} {weight} 14px'>三</span>")
            for weight in ("Regular", "Medium")
        ]
        self.assertEqual(len(actual), 3, actual)
        for i, (ink, light, target) in enumerate(zip(actual, regular, medium, strict=True), 1):
            self.assertGreater(ink, (light + target) / 2, f"第 {i} 横的墨量 {ink}，参考值 {regular} / {medium}")
        self.quit()

    def test_dark_settings_chinese_bottom_strokes_at_100_percent(self):
        family = "Noto Sans CJK SC"
        if self.run_command("fc-match", "-f", "%{family[0]}", family).stdout.decode() != family:
            self.skipTest(f"需要 {family} 以比较笔画")
        gtk = self.root / "config" / "gtk-4.0"
        gtk.mkdir(parents=True)
        (gtk / "settings.ini").write_text(f"[Settings]\ngtk-font-name={family} 11\ngtk-font-rendering=automatic\n")
        self.env["GSK_RENDERER"] = "gl"
        book = self.root / "book.pdf"
        pdf(book)
        _, books, settings = self.driver(
            {"op": "import", "paths": [str(book)]}, {"op": "books"}, {"op": "settings"})
        book_id = books[0]["id"]
        settings.update(appearance="dark", pdf={"mode": "zoom", "value": 1.5})
        self.driver({"op": "settings", "value": settings},
                    {"op": "workspace", "value": {"tabs": [book_id], "active": book_id}})
        self.start("dark")
        self.click(1072, 63)
        self.wait_text("PDF", crop="100x30+804+231")
        screen = self.capture("settings", required=True)
        for glyph, region in (("置", "48x28+801+90"), ("色", "40x26+852+185")):
            with self.subTest(glyph=glyph):
                bottom = self.run_command(
                    "convert", str(screen), "-crop", region, "+repage", "-trim", "+repage",
                    "-gravity", "east", "-crop", "50%x100%+0+0", "+repage", "-threshold", "50%",
                    "-bordercolor", "black", "-border", "1", "-trim", "+repage",
                    "-gravity", "south", "-crop", "x1+0+0", "-depth", "8", "gray:-").stdout
                self.assertGreaterEqual(len(bottom), 8, f"未找到「{glyph}」")
                longest = max((len(list(run)) for ink, run in itertools.groupby(bottom) if ink), default=0)
                self.assertGreaterEqual(longest, len(bottom) / 2,
                                        f"「{glyph}」底部笔画缺失 {list(bottom)}")
        self.quit()

    def test_quit_save_failure_allows_retry(self):
        self.prepare_books()
        self.start("initial")
        state = self.root / "state" / "reader"
        blocked = state.rename(state.with_name("state-backup"))
        state.write_text("blocking workspace writes")
        try:
            self.close_window()
            time.sleep(.5)
            self.assertIsNone(self.process.poll())
            self.capture("save-failed")
        finally:
            state.unlink()
            blocked.rename(state)
        self.quit(window_close=True)
        self.assertTrue((state / "workspace.json").is_file())
