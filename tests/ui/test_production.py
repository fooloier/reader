import http.server
import json
import queue
import re
import threading
import time

from support import ROOT, ARTIFACTS, epub, pdf
from ui.wayland import WaylandDesktop


class Desktop(WaylandDesktop):
    def driver(self, *commands):
        payload = "".join(json.dumps(cmd) + "\n" for cmd in commands)
        result = self.run_command(str(ROOT / "target/debug/reader-driver"), "--native", input=payload, text=True)
        rows = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(rows), len(commands))
        self.assertTrue(all(item["ok"] for item in rows), rows)
        return [item["value"] for item in rows]

    def capture(self, name, *, required=False):
        if not self.screenshots and not required:
            return
        path = (ARTIFACTS if self.screenshots else self.root) / f"{self.prefix}-{name}.png"
        path.write_bytes(self.image())
        return path

    def wait_text(self, expected, crop=None, *, psm=6):
        def recognize(image):
            return self.run_command("tesseract", "stdin", "stdout", "--psm", str(psm), input=image).stdout.decode()

        deadline = time.monotonic() + 8
        while True:
            screen = self.image(crop)
            text = recognize(screen)
            if expected not in text:
                enlarged = self.run_command("magick", "png:-", "-resize", "200%", "png:-", input=screen).stdout
                text = recognize(enlarged)
            if expected in text:
                return
            if self.process.poll() is not None or time.monotonic() >= deadline:
                (ARTIFACTS / f"{self.prefix}-unexpected.png").write_bytes(screen)
                self.fail(f"窗口未出现 {expected!r}，识别结果 {text!r}")
            time.sleep(.08)

    def wait_pdf_page(self, page):
        self.wait_text(f"Reader page {page} selectable text", crop="1100x220+0+90", psm=11)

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

    def translation_server(self, translation="Translation fixture"):
        received = queue.Queue()

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                received.put(data["messages"][0]["content"].split("\n\n", 1)[1])
                body = json.dumps({"choices": [{"finish_reason": "stop", "message": {"content": translation}}]}).encode()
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

    def assert_bottom_stroke(self, crop, label):
        bottom = self.run_command(
            "magick", "png:-", "-colorspace", "gray", "-threshold", "50%", "-negate",
            "-trim", "+repage", "-gravity", "south", "-crop", "x1+0+0", "-depth", "8", "gray:-",
            input=self.image(crop),
        ).stdout
        self.assertGreaterEqual(len(bottom), 8, f"未找到{label}")
        self.assertGreaterEqual(bottom.count(255), len(bottom) / 2, f"{label}底部笔画缺失")

    def test_book_tab_keeps_chinese_bottom_stroke(self):
        self.env["GSK_RENDERER"] = "gl"
        book = self.root / "title.epub"
        epub(book, "重")
        _, books = self.driver({"op": "import", "paths": [str(book)]}, {"op": "books"})
        book_id = books[0]["id"]
        self.driver({"op": "workspace", "value": {"tabs": [book_id], "active": book_id}})
        self.start("title")
        self.wait_text("Some bold and italic text.")
        self.capture("tab")
        self.assert_bottom_stroke("24x20+160+14", "标签书名「重」")
        self.quit()

    def test_translation_keeps_chinese_bottom_stroke(self):
        self.env["GSK_RENDERER"] = "gl"
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["epub"]], "active": ids["epub"]}})
        translation = "色\n量\n整\nTranslation fixture\n这里是译文。\n下一行\n最后一行\nEnd of translation"
        self.translation_server(translation)
        self.start("translation")
        self.wait_text("Some bold and italic text.")
        self.drag(215, 126, 447, 178)
        self.click(480, 200)
        self.wait_text("Translation fixture", crop="220x22+466+306", psm=7)
        self.capture("translation")
        for row, glyph in enumerate("色量整"):
            with self.subTest(glyph=glyph):
                self.assert_bottom_stroke(f"24x22+466+{240 + row * 22}", f"译文「{glyph}」")
        self.move(560, 304)
        for _ in range(2):
            self.send_input("wheel")
            time.sleep(.15)
        self.wait_text("End of translation", crop="300x136+466+240")
        self.click(800, 405)
        self.assertEqual(self.clipboard(), translation)
        self.quit()

    def test_book_tab_groups_its_close_button(self):
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["pdf"], ids["epub"]], "active": ids["pdf"]}})
        self.start("tabs")
        self.wait_pdf_page(1)
        self.key("Right")
        self.wait_pdf_page(2)
        pdf_close, epub_close = 257, 391
        strip = self.image("420x42+0+0")
        colors = self.run_command(
            "magick", "png:-", "-format", f"%[pixel:p{{180,12}}] %[pixel:p{{{pdf_close},12}}] %[pixel:p{{10,12}}]", "info:",
            input=strip,
        ).stdout.split()
        title, close, background = colors
        self.assertNotEqual(title, background)
        self.assertEqual(title, close)

        def close_visible(x):
            crop = self.image(f"14x14+{x - 7}+17")
            shades = self.run_command("magick", "png:-", "-format", "%k", "info:", input=crop).stdout
            return int(shades) > 1

        for x, expected in ((520, (True, False)), (190, (True, False)),
                            (pdf_close, (True, False)), (320, (True, True))):
            self.move(x, 23)
            time.sleep(.15)
            with self.subTest(pointer=x):
                self.assertEqual((close_visible(pdf_close), close_visible(epub_close)), expected)
        self.capture("hovered-tab")
        self.click(320, 23)
        self.move(520, 23)
        self.wait_text("Some bold and italic text.")
        self.assertEqual((close_visible(pdf_close), close_visible(epub_close)), (False, True))
        self.capture("switched-tab")
        self.click(190, 23)
        self.wait_pdf_page(2)
        self.click(epub_close, 23)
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
        self.capture("pdf-selection")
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
        self.click(640, 382)
        self.assertEqual(self.clipboard(), "Translation fixture")
        self.key("Escape", "Right")
        self.wait_pdf_page(2)
        self.click(112, 63)
        self.wait_text("Section Three", crop="120x23+24+192", psm=7)
        self.click(76, 203)
        self.wait_pdf_page(3)
        self.click(450, 63)
        self.wait_pdf_page(3)
        self.capture("fit-page")
        self.click(1035, 64)
        time.sleep(.3)
        self.drag(280, 190, 680, 190)
        self.capture("dark-selection")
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
            return self.run_command("magick", "png:-", "-depth", "8", "gray:-",
                                    input=self.image("360x210+250+100")).stdout

        for tab, text in ((190, "Reader page 1 selectable text"), (320, "Some bold and italic text.")):
            with self.subTest(book=text):
                self.click(tab, 21)
                self.wait_text(text)
                self.move(760, 400)
                time.sleep(.2)
                start = body()
                self.send_input("wheel")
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
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["epub"]], "active": ids["epub"]}})
        self.env["WAYLAND_DEBUG"] = "client"
        self.start("cursor")
        self.wait_text("Some bold and italic text.")
        log = ARTIFACTS / f"{self.prefix}-cursor.log"

        def cursor_at(y):
            self.move(340, y)
            time.sleep(.1)
            shapes = re.findall(r"wp_cursor_shape_device_v1#\d+\.set_shape\(\d+, (\d+)\)", log.read_text())
            self.assertTrue(shapes)
            return int(shapes[-1])

        self.assertEqual(cursor_at(178), 9)
        self.move(340, 400)
        self.send_input("wheel")
        time.sleep(.5)
        for area, y in (("toolbar", 60), ("tabs", 20)):
            with self.subTest(area=area):
                self.assertNotEqual(cursor_at(y), 9)
        self.quit()

    def test_translate_button_follows_theme_and_hover(self):
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["epub"]], "active": ids["epub"]}})
        self.start("translate")
        self.wait_text("Some bold and italic text.")

        def colors():
            return self.run_command(
                "magick", "png:-", "-format", "%[pixel:p{16,20}] %[pixel:p{461,192}] %[pixel:p{440,202}]", "info:",
                input=self.image("540x230+0+0"),
            ).stdout.split()

        for theme in ("light", "dark"):
            if theme == "dark":
                self.click(1035, 64)
                time.sleep(.3)
            self.drag(215, 126, 447, 178)
            time.sleep(.2)
            accent, normal, paper = colors()
            self.capture(f"{theme}-default")
            self.move(480, 202)
            time.sleep(.2)
            self.capture(f"{theme}-hover")
            with self.subTest(theme=theme):
                self.assertNotEqual(normal, paper)
                self.assertNotEqual(normal, accent)
                self.assertEqual(colors()[1], accent)
            self.send_input("press 272")
            time.sleep(.15)
            self.capture(f"{theme}-pressed")
            self.move(540, 300)
            self.send_input("release 272")
            self.click(540, 300)
        self.quit()

    def test_epub_anchor_reflow_and_copy(self):
        ids = self.prepare_books()
        received = self.translation_server()
        self.driver({"op": "workspace", "value": {"tabs": [ids["epub"]], "active": ids["epub"]}})
        self.start("initial")
        self.wait_text("Some bold and italic text.")
        self.capture("epub")
        self.drag(215, 126, 447, 178)
        self.capture("selection")
        self.key("ctrl+c")
        selected = self.clipboard()
        self.assertIn("第一章", selected)
        self.assertIn("Some bold and italic text", selected)
        self.click(480, 200)
        self.assertEqual(received.get(timeout=8), selected)
        self.wait_text("Translation fixture")
        self.capture("epub-translation")
        self.key("Escape")
        self.click(112, 63)
        time.sleep(.25)
        self.click(58, 180)
        self.wait_text("Paragraph 30.")
        self.click(1060, 784)
        time.sleep(.25)
        self.capture("settings")
        self.click(1063, 366)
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
        self.click(1060, 784)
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
        message = self.image("120x20+24+774")
        shades = self.run_command("magick", "png:-", "-format", "%k", "info:", input=message).stdout
        self.assertEqual(int(shades), 1, "空闲书架不应显示状态文字")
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
        self.resize(680, 800)
        self.move(610, 440)
        time.sleep(.25)

        def epub_cover():
            return self.image("190x180+250+120")

        before = epub_cover()
        for dismiss, point in (("cover", (120, 195)), ("tab", (195, 21)), ("escape", None)):
            self.key("ctrl+comma")
            time.sleep(.4)
            self.capture(dismiss)
            self.assertTrue(epub_cover() != before, "设置应覆盖部分书架")
            if point:
                self.click(*point)
                self.move(610, 440)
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
        self.click(244, 439)
        time.sleep(.2)
        self.key("Return")
        time.sleep(.3)
        self.capture("rename")

        self.key("ctrl+a")
        self.paste("Retitled Book")
        self.key("Return")
        self.wait_text("Retitled Book")
        self.click(115, 325)
        self.wait_pdf_page(1)
        self.key("ctrl+w")
        self.wait_text("Retitled Book")
        self.click(112, 63)
        self.wait_text("Retitled Book", crop="340x52+96+128")
        before = self.capture("list-before-resize", required=True)
        self.drag(95, 104, 165, 104)
        time.sleep(.2)
        after = self.capture("list-after-resize", required=True)

        def title_left(image):
            rows = self.run_command("tesseract", str(image), "stdout", "--psm", "11", "tsv", text=True).stdout.splitlines()
            return next(int(row.split("\t")[6]) for row in rows if row.endswith("\tRetitled"))

        self.assertGreater(title_left(after), title_left(before) + 50)
        self.click(460, 205, right=True)
        time.sleep(.2)
        self.key("Down", "Return")
        time.sleep(.4)
        self.capture("delete")
        self.wait_text("READER EPUB", crop="128x29+435+340", psm=7)
        self.click(685, 455)
        time.sleep(.3)
        self.quit()
        books, = self.driver({"op": "books"})
        self.assertEqual([(book["id"], book["display_title"]) for book in books], [(ids["pdf"], "Retitled Book")])
        self.assertEqual(books[0]["metadata"]["title"], "Reader PDF")
        self.assertTrue((self.root / "book.epub").is_file())
        self.assertTrue((self.root / "book.pdf").is_file())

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
