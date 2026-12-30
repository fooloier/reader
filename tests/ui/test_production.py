import http.server
import json
import queue
import re
import threading
import time
import zipfile

from support import ROOT, ARTIFACTS, bookmarked_epub, epub, pdf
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

    def wait_pdf_zoom(self, percent):
        self.wait_text(f"{percent}%", crop="40x22+316+53", psm=7)

    def reading_pixels(self):
        return self.run_command("magick", "png:-", "-depth", "8", "gray:-",
                                input=self.image("360x210+250+100")).stdout

    def test_pdf_bookmarks_center_on_open(self):
        book = self.root / "sections.pdf"
        titles = [(f"Section {i + 1}" + (" with a long heading that wraps across lines" if i % 3 == 0 else ""), i)
                  for i in range(60)]
        pdf(book, pages=60, bookmarks=titles)
        self.check_bookmark_center(book, {"format": "pdf", "page": 30, "fraction": 0.0},
                                   "Reader page 31", "Reader page 32")

    def test_epub_bookmarks_center_on_open(self):
        book = self.root / "sections.epub"
        bookmarked_epub(book)
        self.check_bookmark_center(book, {"format": "epub", "href": "/OPS/one.xhtml", "anchor": "p30"},
                                   "Paragraph 30.", "Paragraph 31.")

    def check_bookmark_center(self, book, location, initial, following):
        _, books = self.driver({"op": "import", "paths": [str(book)]}, {"op": "books"})
        book_id = books[0]["id"]
        self.driver({"op": "position", "id": book_id, "location": location},
                    {"op": "workspace", "value": {"tabs": [book_id], "active": book_id}})
        self.start("reading")
        self.wait_text(initial, crop="1100x140+0+86", psm=11)

        panel_top = 126
        panel_height = self.height - panel_top - 32

        def marker_center():
            rail = self.run_command("magick", "png:-", "-depth", "8", "rgb:-",
                                    input=self.image(f"1x{panel_height}+17+{panel_top}")).stdout
            rows = [i for i, (r, g) in enumerate(zip(rail[::3], rail[1::3])) if r > g + 100]
            self.assertTrue(rows, "当前书签不在可见区域内")
            return (rows[0] + rows[-1] + 1) / 2

        def open_panel(name):
            self.click(112, 63)
            time.sleep(.35)
            self.capture(name)
            self.assertAlmostEqual(marker_center(), panel_height / 2, delta=2)

        open_panel("open")
        self.move(120, 450)
        self.wheel()
        time.sleep(.3)
        self.assertLess(marker_center(), panel_height / 2)
        self.key("Escape")
        open_panel("reopen")
        self.click(75, panel_top + panel_height // 2 + 26)
        self.wait_text(following, crop="1100x140+0+86", psm=11)
        time.sleep(.25)
        self.capture("jump")
        self.assertGreater(marker_center(), panel_height / 2)
        self.quit()
        books, = self.driver({"op": "books"})
        if location["format"] == "pdf":
            self.assertEqual(books[0]["location"]["page"], 31)
        else:
            self.assertEqual(books[0]["location"]["anchor"], "p31")

    def prepare_books(self, page_content=None):
        source = self.root / "book.pdf"
        pdf(source, "Reader PDF", pages=12, page_height=330, page_content=page_content,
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

    def translation_server(self, translation="Translation fixture", *, respond=None):
        received = queue.Queue()

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                source = data["messages"][0]["content"].split("\n\n", 1)[1]
                received.put(source)
                status = respond(data["model"]) if respond else 200
                if status is None:
                    return
                if status != 200:
                    self.send_error(status)
                    return
                result = translation(source) if callable(translation) else translation
                body = json.dumps({"choices": [{"finish_reason": "stop", "message": {"content": result}}]}).encode()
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

    def test_dictionary_parallel_cache_and_retry(self):
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["epub"]], "active": ids["epub"]}})
        release = threading.Event()
        retry = threading.Event()
        parallel = threading.Barrier(2, timeout=3)

        def translate(source):
            if not retry.is_set():
                parallel.wait()
            if source == "bold":
                return "大胆的; 粗体的；大胆的"
            release.wait(3)
            return "一些<w>粗体的</w>和斜体的文字。" if retry.is_set() else "无标记的整句"

        received = self.translation_server(translate)
        self.addCleanup(release.set)
        self.start("dictionary")
        self.wait_text("Some bold and italic text.")
        self.drag(269, 178, 309, 178)
        self.key("ctrl+c")
        self.assertEqual(self.clipboard(), "bold")
        self.assertTrue(received.empty())
        self.click(340, 200)
        sentence = "Some <w>bold</w> and italic text."
        self.assertCountEqual([received.get(timeout=2), received.get(timeout=2)], ["bold", sentence])
        time.sleep(.25)
        self.capture("partial")
        self.click(650, 405)
        self.assertEqual(self.clipboard(), "大胆的；粗体的")
        release.set()
        time.sleep(.25)
        self.capture("failed")
        retry.set()
        self.click(590, 405)
        self.assertEqual(received.get(timeout=2), sentence)
        time.sleep(.25)
        self.capture("ready")
        self.click(650, 405)
        self.assertEqual(self.clipboard(), "大胆的；粗体的\n此处译为：粗体的")
        self.quit()
        self.start("cache")
        self.wait_text("Some bold and italic text.")
        self.drag(269, 178, 309, 178)
        self.key("ctrl+c")
        self.assertEqual(self.clipboard(), "bold")
        self.key("ctrl+shift+t")
        time.sleep(.25)
        self.click(650, 405)
        self.assertEqual(self.clipboard(), "大胆的；粗体的\n此处译为：粗体的")
        self.assertTrue(received.empty())
        self.quit()

    def test_dictionary_pdf_neighboring_words(self):
        def page(i, body):
            return body + b"\nBT /F1 24 Tf 40 200 Td [(ba) -40 (nk account) -278 (details.)] TJ ET"

        ids = self.prepare_books(page)
        self.driver({"op": "workspace", "value": {"tabs": [ids["pdf"]], "active": ids["pdf"]}})

        def translate(source):
            if "<w>bank</w>" in source:
                return "<w>银行</w>账户详情"
            if "<w>account</w>" in source:
                return "银行<w>账户</w>详情"
            return "释义"

        received = self.translation_server(translate)
        self.start("neighbors")
        self.wait_pdf_page(1)
        for word, left, right, meaning in [("bank", 291, 342, "银行"), ("account", 350, 430, "账户")]:
            self.drag(left, 220, right, 220)
            self.key("ctrl+c")
            self.assertEqual(self.clipboard(), word)
            self.key("ctrl+shift+t")
            sentence = "bank account details.".replace(word, f"<w>{word}</w>")
            self.assertCountEqual([received.get(timeout=2), received.get(timeout=2)], [word, sentence])
            time.sleep(.25)
            self.capture(word)
            self.click(right + 350, 447)
            self.assertEqual(self.clipboard(), "释义\n此处译为：" + meaning)
        self.drag(505, 220, 291, 220)
        self.key("ctrl+c")
        self.assertEqual(self.clipboard(), "bank account details")
        self.quit()

    def test_dictionary_pdf_same_word_different_sentences(self):
        def page(i, body):
            return (body + b"\nBT /F1 24 Tf 40 200 Td (bank of the river.) Tj ET"
                    b"\nBT /F1 24 Tf 40 140 Td (bank account.) Tj ET")

        ids = self.prepare_books(page)
        self.driver({"op": "workspace", "value": {"tabs": [ids["pdf"]], "active": ids["pdf"]}})

        def translate(source):
            if source == "bank":
                return "银行；河岸"
            return "<w>河岸</w>。" if "river" in source else "<w>银行</w>账户。"

        received = self.translation_server(translate)
        self.start("pdf")
        self.wait_pdf_page(1)
        self.click(1035, 64)
        for y, expected, meaning in [(220, ["bank", "<w>bank</w> of the river."], "河岸"),
                                     (280, ["<w>bank</w> account."], "银行")]:
            self.drag(342, y, 291, y)
            self.key("ctrl+c")
            self.assertEqual(self.clipboard(), "bank")
            self.key("ctrl+shift+t")
            self.assertCountEqual([received.get(timeout=2) for _ in expected], expected)
            time.sleep(.25)
            self.capture(f"ready-{y}")
            self.click(640, y + 227)
            self.assertEqual(self.clipboard(), "银行；河岸\n此处译为：" + meaning)
            self.key("Escape")
        self.assertTrue(received.empty())
        self.quit()

    def test_translation_gateway_failure_and_retry(self):
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["epub"]], "active": ids["epub"]}})
        models = []
        release = threading.Event()

        def respond(model):
            models.append(model)
            if len(models) == 2:
                release.wait(3)
            return 504 if len(models) <= 3 else 200

        received = self.translation_server(respond=respond)
        self.addCleanup(release.set)
        self.start("gateway")
        self.wait_text("Some bold and italic text.")
        self.drag(215, 126, 447, 178)
        self.click(480, 200)
        source = received.get(timeout=5)
        self.assertEqual(received.get(timeout=2), source)
        self.wait_text("9B", crop="380x190+463+193", psm=11)
        self.capture("fallback")
        self.key("ctrl+shift+t")
        release.set()
        self.wait_text("504", crop="325x23+505+294", psm=7)
        self.capture("failed")
        self.assertTrue(received.empty())
        self.click(800, 360)
        self.wait_text("Translation fixture")
        self.assertEqual([received.get(timeout=1) for _ in range(2)], [source, source])
        self.assertEqual(models, ["Index-Translate-35B-A3B", "Index-Translate-9B"] * 2)
        self.capture("recovered")
        self.click(800, 405)
        self.assertEqual(self.clipboard(), "Translation fixture")
        self.quit()

    def test_translation_time_limit_and_dismissal(self):
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["epub"]], "active": ids["epub"]}})
        release = threading.Event()
        models = []

        def respond(model):
            models.append(model)
            if len(models) <= 2:
                release.wait(15)
                return None
            if len(models) == 3:
                release.wait(3)
                return 504
            return 200

        received = self.translation_server(respond=respond)
        self.addCleanup(release.set)
        self.start("deadline")
        self.wait_text("Some bold and italic text.")
        self.click(1035, 64)
        time.sleep(.25)
        paper = self.image("100x40+505+280")
        self.drag(215, 126, 447, 178)
        self.click(480, 200)
        source = received.get(timeout=3)
        started = time.monotonic()
        self.capture("primary-dark")
        self.assertEqual(received.get(timeout=4.5), source)
        self.assertEqual(models, ["Index-Translate-35B-A3B", "Index-Translate-9B"])
        self.wait_text("9B", crop="380x190+463+193", psm=11)
        self.capture("fallback-dark")
        time.sleep(max(0, started + 10.2 - time.monotonic()))
        self.capture("timeout-dark")
        self.click(805, 355)
        self.capture("retry-dark")
        self.assertEqual(received.get(timeout=1), source)
        self.key("Escape")
        deadline = time.monotonic() + 1
        while self.image("100x40+505+280") != paper:
            if time.monotonic() >= deadline:
                self.capture("escape-failed")
                self.fail("按 Escape 后翻译面板未关闭")
            time.sleep(.04)
        release.set()
        with self.assertRaises(queue.Empty):
            received.get(timeout=.5)
        self.capture("dismissed")
        self.key("ctrl+shift+t")
        self.wait_text("Translation fixture")
        self.capture("recovered-dark")
        self.quit()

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
            self.wheel()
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

        def divider_x(y):
            bounds = self.run_command(
                "magick", "png:-", "-format", "%@", "info:", input=self.image(f"16x10+81+{y}"),
            ).stdout.decode()
            width, _, left, _ = map(int, re.split(r"[x+]", bounds))
            self.assertEqual(width, 1)
            return left

        self.assertEqual(divider_x(16), divider_x(59), "Reader 和导入工具组的分隔线应对齐")

        def ink_center(x, width):
            bounds = self.run_command(
                "magick", "png:-", "-crop", f"{width}x34+{x}+4", "+repage",
                "-colorspace", "gray", "-threshold", "55%", "-negate", "-format", "%@", "info:",
                input=strip,
            ).stdout.decode()
            _, height, _, top = map(int, re.split(r"[x+]", bounds))
            self.assertGreater(height, 0)
            return top + height / 2

        brand = ink_center(28, 54)
        for label, x, width in (("书架", 110, 34), ("Reader PDF", 170, 80), ("关闭", pdf_close - 8, 16)):
            with self.subTest(label=label):
                self.assertAlmostEqual(ink_center(x, width), brand, delta=1)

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

    def test_pdf_cross_page_body_translation(self):
        def annotated(i, body):
            header = b"BT /F1 12 Tf 40 315 Td (Chapter One) Tj ET\n"
            note = (b"BT /F1 24 Tf 40 205 Td (See results) Tj /F1 14 Tf 9 Ts (1) Tj 0 Ts ET\n"
                    b"/Note BMC /Span BMC BT /F1 14 Tf 40 92 Td (Tagged note) Tj ET EMC EMC\n"
                    b"BT /F1 14 Tf 40 50 Td (1 Source note) Tj 0 -16 Td (continued here) Tj ET\n")
            footer = f"BT /F1 12 Tf 295 10 Td ({41 + i}) Tj ET".encode()
            return header + body + b"\n" + note + footer

        ids = self.prepare_books(annotated)
        responses = iter([429])
        received = self.translation_server(respond=lambda _: next(responses, 200))
        self.driver({"op": "workspace", "value": {"tabs": [ids["pdf"]], "active": ids["pdf"]}})
        self.start("body")
        self.wait_pdf_page(1)
        self.drag(625, 495, 288, 156)
        self.key("ctrl+c")
        raw = self.clipboard()
        self.assertIn("Tagged note", raw)
        self.assertIn("1 Source note", raw)
        self.assertIn("continued here", raw)
        self.assertIn("41", raw)
        self.assertIn("Chapter One", raw)
        self.key("ctrl+shift+t")
        body = received.get(timeout=8)
        self.assertEqual(body, "Reader page 1 selectable text\nSee results1\nReader page 2 selectable text")
        time.sleep(.2)
        self.capture("retry")
        self.click(650, 334)
        self.assertEqual(received.get(timeout=4), body)
        self.wait_text("Translation fixture")
        self.capture("body")
        self.click(640, 382)
        self.assertEqual(self.clipboard(), "Translation fixture")
        self.key("ctrl+c")
        self.assertEqual(self.clipboard(), raw)
        self.key("Escape")
        self.click(1035, 64)
        self.drag(288, 156, 625, 495)
        self.key("ctrl+c")
        self.assertEqual(self.clipboard(), raw)
        self.drag(288, 156, 563, 495)
        self.key("ctrl+c")
        last_line = self.clipboard().splitlines()[-1]
        self.assertTrue(last_line.startswith("Reader page 2"))
        self.click(590, 520)
        self.assertEqual(received.get(timeout=4), body.rsplit("\n", 1)[0] + "\n" + last_line)
        self.wait_text("Translation fixture")
        self.capture("dark-body")
        self.key("Escape")
        self.drag(288, 374, 392, 390)
        self.key("ctrl+c")
        note = self.clipboard()
        self.assertIn("1 Source note", note)
        self.key("ctrl+shift+t")
        self.assertEqual(received.get(timeout=4), note)
        self.wait_text("Translation fixture")
        self.key("Escape")
        self.drag(545, 417, 360, 450)
        self.key("ctrl+c")
        margins = self.clipboard()
        self.assertEqual(margins, "41\nChapter One")
        self.key("ctrl+shift+t")
        time.sleep(.2)
        self.capture("no-body")
        self.key("Escape", "ctrl+shift+t")
        with self.assertRaises(queue.Empty):
            received.get(timeout=.4)
        self.key("ctrl+c")
        self.assertEqual(self.clipboard(), margins)
        self.quit()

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
        self.wait_text("Translation fixture", crop="350x100+310+215")
        self.capture("translation")
        self.click(640, 382)
        self.assertEqual(self.clipboard(), "Translation fixture")
        self.key("Escape", "Right")
        self.wait_pdf_page(2)
        self.click(112, 63)
        self.wait_text("Section Three", crop="120x23+24+192", psm=7)
        for y, page in ((203, 3), (179, 1), (203, 3)):
            self.click(76, y)
            self.wait_pdf_page(page)
        self.key("Escape")
        self.click(450, 63)
        self.wait_pdf_page(3)
        self.capture("fit-page")
        self.click(1035, 64)
        time.sleep(.3)
        self.drag(280, 190, 680, 190)
        self.capture("dark-selection")
        self.key("ctrl+c")
        self.assertIn("3 selectable text", self.clipboard())
        self.quit(window_close=True)
        books, workspace, settings = self.driver({"op": "books"}, {"op": "workspace"}, {"op": "settings"})
        self.assertEqual(settings["pdf"], {"mode": "zoom", "value": 1.0})
        locations = {book["id"]: book["location"] for book in books}
        self.assertEqual(locations[ids["pdf"]]["view"], {"mode": "fit_page"})
        self.assertEqual(locations[ids["pdf"]]["page"], 2)
        self.assertEqual(locations[ids["epub"]], background)
        self.assertEqual(workspace, {"tabs": [ids["pdf"], ids["epub"]], "active": ids["pdf"]})
        self.start("restored-pdf")
        self.wait_pdf_page(3)
        self.capture("restored-pdf")
        self.quit()

    def test_pdf_zoom_is_independent_per_book(self):
        first = self.prepare_books()["pdf"]
        other = self.root / "second.pdf"
        pdf(other, "Second PDF", pages=12)
        imported, = self.driver({"op": "import", "paths": [str(other)]})
        second = imported[0]["id"]
        self.driver({"op": "position", "id": first, "location": {"format": "pdf", "page": 1, "fraction": 0.0}},
                    {"op": "workspace", "value": {"tabs": [first, second], "active": first}})
        self.start("two-books")
        self.wait_pdf_page(2)
        self.wait_pdf_zoom(100)
        self.move(630, 360)
        self.wheel(-1, ctrl=True)
        self.wait_pdf_zoom(105)
        self.click(320, 23)
        self.wait_pdf_page(1)
        self.wait_pdf_zoom(100)
        self.click(379, 63)
        self.wait_pdf_zoom(125)
        self.click(190, 23)
        self.wait_pdf_page(2)
        self.wait_pdf_zoom(105)
        self.quit()

        self.start("restored-zooms")
        self.wait_pdf_page(2)
        self.wait_pdf_zoom(105)
        self.click(320, 23)
        self.wait_pdf_page(1)
        self.wait_pdf_zoom(125)
        self.click(1060, 784)
        self.click(1063, 378)
        self.wait_pdf_zoom(150)
        self.click(850, 318)
        self.capture("fit-width")
        self.click(190, 23)
        self.wait_pdf_page(2)
        self.wait_pdf_zoom(105)
        self.quit()
        books, = self.driver({"op": "books"})
        views = {b["id"]: b["location"]["view"] for b in books if b["format"] == "pdf"}
        self.assertEqual(views[second], {"mode": "fit_width"})
        self.assertAlmostEqual(views[first]["value"], 1.05, places=6)

    def test_ctrl_wheel_zooms_only_pdf_content(self):
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["pdf"], ids["epub"]], "active": ids["pdf"]}})
        self.start("zoom")
        self.wait_pdf_page(1)
        self.key("Right")
        self.wait_pdf_page(2)
        self.click(112, 63)
        self.move(80, 200)
        self.wheel(-1, ctrl=True)
        time.sleep(.25)
        self.wait_pdf_zoom(100)
        self.move(640, 400)
        for steps, expected in ((-1, 105), (-1, 110), (1, 105)):
            self.wheel(steps, ctrl=True)
            self.wait_pdf_zoom(expected)
            self.wait_pdf_page(2)
        self.capture("zoomed")
        self.click(379, 63)
        self.wait_pdf_zoom(130)
        self.click(292, 63)
        self.wait_pdf_zoom(105)
        self.click(320, 23)
        self.wait_text("Some bold and italic text.")
        self.move(640, 400)
        before = self.reading_pixels()
        self.wheel(ctrl=True)
        time.sleep(.4)
        self.assertTrue(before[96 * 360:] == self.reading_pixels()[:-96 * 360],
                        "EPUB 中 Ctrl + 滚轮应保持普通滚动")
        self.quit()
        books, settings = self.driver({"op": "books"}, {"op": "settings"})
        self.assertEqual(settings["pdf"], {"mode": "zoom", "value": 1.0})
        self.assertEqual(settings["epub"]["size"], 20.0)
        location = next(b["location"] for b in books if b["id"] == ids["pdf"])
        self.assertEqual(location["view"]["mode"], "zoom")
        self.assertAlmostEqual(location["view"]["value"], 1.05, places=6)
        self.assertEqual(location["page"], 1)
        self.assertAlmostEqual(location["fraction"], 0., delta=.01)

    def test_reading_wheel_moves_through_intermediate_positions(self):
        ids = self.prepare_books()
        self.driver({"op": "workspace", "value": {"tabs": [ids["pdf"], ids["epub"]], "active": ids["pdf"]}})
        config = self.root / "config/gtk-4.0"
        config.mkdir(parents=True, exist_ok=True)
        (config / "settings.ini").write_text("[Settings]\ngtk-enable-animations=true\n")
        self.start("wheel")

        for tab, text, step in ((190, "Reader page 1 selectable text", 64),
                                (320, "Some bold and italic text.", 96)):
            with self.subTest(book=text):
                self.click(tab, 21)
                self.wait_text(text)
                self.move(760, 400)
                time.sleep(.2)
                start = self.reading_pixels()
                self.wheel()
                deadline = time.monotonic() + .5
                middle = self.reading_pixels()
                while middle == start and time.monotonic() < deadline:
                    middle = self.reading_pixels()
                time.sleep(.3)
                end = self.reading_pixels()
                self.capture(f"wheel-tab-{tab}")
                self.assertTrue(start != end and middle not in (start, end), "滚动一格时正文未经过中间位置")
                self.assertTrue(start[step * 360:] == end[:-step * 360], f"滚轮一格应将正文上移 {step} 像素")
        self.quit()

    def test_epub_chapter_edges(self):
        book = self.prepare_books()["epub"]
        self.driver({"op": "workspace", "value": {"tabs": [book], "active": book}})
        self.start("chapter-edges")
        first = "Some bold and italic text."
        self.wait_text(first)

        def hover(x, y):
            self.move(x, y)
            time.sleep(.25)

        def strip(x):
            return self.image(f"36x660+{x}+96")

        hover(600, 400)
        paper = strip(12)
        body = self.reading_pixels()
        hover(28, 200)
        self.assertEqual(strip(12), paper)
        hover(1095, 300)
        self.assertEqual(strip(1034), paper)
        hover(1048, 112)
        self.capture("next")
        self.assertNotEqual(strip(1034), paper)
        self.assertEqual(self.reading_pixels(), body)
        hover(1048, 64)
        self.assertEqual(strip(1034), paper)
        self.drag(1050, 245, 1050, 380)
        self.drag(1050, 310, 925, 310)
        self.move(1050, 310)
        self.send_input("press 272")
        time.sleep(.15)
        self.capture("pressed")
        self.move(930, 310)
        time.sleep(.1)
        self.move(1050, 310)
        self.send_input("release 272")
        time.sleep(.4)
        self.wait_text(first)
        self.wheel()
        time.sleep(.35)
        self.assertTrue(body[96 * 360:] == self.reading_pixels()[:-96 * 360])
        self.click(1050, 736)
        self.wait_text("The end.")
        hover(1060, 700)
        self.assertEqual(strip(1034), paper)
        self.click(1035, 64)
        hover(26, 710)
        self.capture("previous-dark")
        self.assertNotEqual(strip(12), strip(1034))
        self.click(26, 710)
        self.wait_text(first)
        self.resize(700, 800)
        hover(560, 400)
        narrow = strip(636)
        hover(655, 370)
        self.capture("narrow")
        self.assertEqual(strip(636), narrow)
        self.click(655, 370)
        time.sleep(.4)
        self.wait_text(first)
        self.quit()

    def test_epub_edges_with_selection_and_panels(self):
        book = self.prepare_books()["epub"]
        self.driver({"op": "workspace", "value": {"tabs": [book], "active": book}})
        received = self.translation_server()
        self.start("edge-selection")
        self.wait_text("Some bold and italic text.")
        self.drag(215, 126, 1048, 178)
        self.key("ctrl+c")
        selected = self.clipboard()
        self.assertIn("Some bold and italic text.", selected)
        self.capture("selection")
        self.click(1060, 202)
        self.assertEqual(received.get(timeout=3), selected)
        self.wait_text("Translation fixture")
        self.capture("translation")
        self.key("Escape")
        self.click(1072, 64)
        time.sleep(.35)
        self.move(746, 420)
        time.sleep(.25)
        self.capture("settings")
        self.click(746, 420)
        self.wait_text("The end.")
        self.key("Escape")
        self.click(112, 63)
        time.sleep(.35)
        self.move(340, 460)
        time.sleep(.25)
        self.capture("contents")
        self.click(340, 460)
        self.wait_text("Some bold and italic text.")
        self.quit()

    def test_epub_publisher_margins_and_long_urls(self):
        book = self.root / "publisher.epub"
        epub(book)
        with zipfile.ZipFile(book) as archive:
            entries = {name: archive.read(name) for name in archive.namelist()}
        entries["OPS/two.xhtml"] = f'''<html xmlns="http://www.w3.org/1999/xhtml">
            <head><style>body {{ margin: 0 5pt; padding: 0; }}
                h1 {{ margin: 0; background: black; color: white; }}</style></head>
            <body><h1 id="second">Publisher margins</h1>
            <p>https://example.org/{"x" * 240}</p></body></html>'''
        with zipfile.ZipFile(book, "w") as archive:
            for name, content in entries.items():
                archive.writestr(name, content)
        imported, = self.driver({"op": "import", "paths": [str(book)]})
        book_id = imported[0]["id"]
        self.driver({"op": "position", "id": book_id,
                     "location": {"format": "epub", "href": "/OPS/two.xhtml", "anchor": ""}},
                    {"op": "workspace", "value": {"tabs": [book_id], "active": book_id}})
        self.start("publisher")
        self.wait_text("Publisher margins", crop="1100x60+0+86", psm=7)
        self.capture("margins")
        line = self.run_command("magick", "png:-", "-depth", "8", "gray:-",
                                input=self.image("1100x1+0+90")).stdout
        self.assertAlmostEqual(line.index(0), 197, delta=1)
        self.assertAlmostEqual(line.rindex(0), 902, delta=1)
        self.click(25, 420)
        self.wait_text("Some bold and italic text.")
        self.quit()

    def test_epub_middle_chapter_edge_link(self):
        book = self.root / "margin.epub"
        epub(book)
        with zipfile.ZipFile(book) as archive:
            entries = {name: archive.read(name) for name in archive.namelist()}
        entries["OPS/book.opf"] = entries["OPS/book.opf"].decode().replace(
            "</manifest>", '<item id="three" href="three.xhtml" media-type="application/xhtml+xml"/></manifest>'
        ).replace("</spine>", '<itemref idref="three"/></spine>')
        entries["OPS/two.xhtml"] = '''<html xmlns="http://www.w3.org/1999/xhtml"><body>
            <h1 id="second">Middle chapter</h1>
            <a href="one.xhtml" style="position:fixed;right:6px;top:160px;width:52px;height:50px">Back</a>
            </body></html>'''
        entries["OPS/three.xhtml"] = '<html xmlns="http://www.w3.org/1999/xhtml"><body><h1>Last chapter</h1></body></html>'
        with zipfile.ZipFile(book, "w") as archive:
            for name, content in entries.items():
                archive.writestr(name, content)
        imported, = self.driver({"op": "import", "paths": [str(book)]})
        book_id = imported[0]["id"]
        self.driver({"op": "workspace", "value": {"tabs": [book_id], "active": book_id}})
        self.start("middle")
        self.wait_text("Some bold and italic text.")
        self.click(1050, 145)
        self.wait_text("Middle chapter")
        self.click(1064, 265)
        self.wait_text("Some bold and italic text.")
        self.key("Right")
        self.wait_text("Middle chapter")
        self.click(1064, 645)
        self.wait_text("Last chapter")
        self.click(26, 130)
        self.wait_text("Middle chapter")
        self.click(26, 720)
        self.wait_text("Some bold and italic text.")
        self.quit()

    def test_epub_wheel_accumulates_quick_steps(self):
        book = self.prepare_books()["epub"]
        self.driver({"op": "workspace", "value": {"tabs": [book], "active": book}})
        self.start("wheel")
        self.wait_text("Some bold and italic text.")
        self.move(760, 400)
        time.sleep(.2)

        def pixels(y):
            return self.run_command("magick", "png:-", "-depth", "8", "gray:-",
                                    input=self.image(f"350x140+210+{y}")).stdout

        start = pixels(100)
        target = pixels(100 + 5 * 96)
        self.assertNotEqual(start, target)
        for step, expected in ((1, target), (-1, start)):
            for _ in range(5):
                self.wheel(step)
                time.sleep(.03)
            time.sleep(.35)
            self.assertTrue(pixels(100) == expected, "连续滚动未到达预期位置")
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
        self.wheel()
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
            line = self.run_command(
                "magick", "png:-", "-depth", "8", "rgb:-", input=self.image("24x1+440+202"),
            ).stdout
            pixels = list(zip(line[::3], line[1::3], line[2::3]))
            return pixels[0], pixels[15], pixels[16], pixels[-1]

        for theme in ("light", "dark"):
            if theme == "dark":
                self.click(1035, 64)
                time.sleep(.3)
            self.drag(215, 126, 447, 178)
            time.sleep(.2)
            paper, border, inset, normal = colors()
            self.capture(f"{theme}-default")
            self.move(480, 202)
            time.sleep(.2)
            self.capture(f"{theme}-hover")
            hover = colors()[-1]
            self.send_input("press 272")
            time.sleep(.15)
            self.capture(f"{theme}-pressed")
            pressed = colors()[-1]
            with self.subTest(theme=theme):
                self.assertNotEqual(normal, paper)
                self.assertNotEqual(normal, border)
                self.assertEqual(inset, normal, "翻译按钮只保留一像素细边")
                self.assertEqual(len({normal, hover, pressed}), 3)
                for fill in (normal, hover, pressed):
                    self.assertEqual(sum(fill) > 3 * 128, theme == "light")
            self.move(540, 300)
            self.send_input("release 272")
            self.click(540, 300)
        self.quit()

    def test_epub_typography_is_independent_per_book(self):
        first = self.prepare_books()["epub"]
        other = self.root / "second.epub"
        epub(other, "Second EPUB")
        imported, defaults = self.driver({"op": "import", "paths": [str(other)]}, {"op": "settings"})
        second = imported[0]["id"]
        position = {"format": "epub", "href": "/OPS/one.xhtml", "anchor": "p30"}
        self.driver({"op": "position", "id": first, "location": position},
                    {"op": "workspace", "value": {"tabs": [first, second], "active": first}})

        def check_size(size):
            self.wait_text(f"{size}pt", crop="51x22+1044+773", psm=7)

        self.start("two-epubs")
        self.wait_text("Paragraph 30.")
        check_size(20)
        self.click(1060, 784)
        for y in (366, 422, 478, 534):
            self.click(1063, y)
        self.click(1063, 310)
        self.key("Down", "Return")
        check_size(22)
        self.capture("first-settings")
        self.click(320, 23)
        self.wait_text("Some bold and italic text.")
        check_size(20)
        self.click(1060, 784)
        self.click(823, 366)
        check_size(18)
        self.click(190, 23)
        check_size(22)
        self.quit()
        books, settings = self.driver({"op": "books"}, {"op": "settings"})
        self.assertEqual(settings["epub"], defaults["epub"])
        locations = {b["id"]: b["location"] for b in books if b["format"] == "epub"}
        style = locations[first]["view"]
        self.assertNotEqual(style["font"], defaults["epub"]["font"])
        self.assertEqual(style["size"], 22)
        self.assertAlmostEqual(style["line_height"], 1.8, places=6)
        self.assertEqual(style["paragraph_gap"], 1.25)
        self.assertEqual(style["width"], 800)
        self.assertEqual(locations[first], dict(position, view=style))
        self.assertEqual(locations[second]["view"], dict(defaults["epub"], size=18))

        self.start("restored-epubs")
        check_size(22)
        self.wait_text("Paragraph 30.", crop="1100x140+0+86", psm=11)
        self.capture("restored-first")
        self.click(320, 23)
        self.wait_text("Some bold and italic text.")
        check_size(18)
        self.quit()

    def test_epub_scroll_restores_inside_unmarked_paragraph(self):
        book = self.root / "unmarked.epub"
        epub(book)
        with zipfile.ZipFile(book) as archive:
            entries = {name: archive.read(name) for name in archive.namelist()}
        entries["OPS/one.xhtml"] = re.sub(rb' id="p\d+"', b'', entries["OPS/one.xhtml"])
        with zipfile.ZipFile(book, "w") as archive:
            for name, data in entries.items():
                archive.writestr(name, data)
        _, books = self.driver({"op": "import", "paths": [str(book)]}, {"op": "books"})
        book_id = books[0]["id"]
        self.driver({"op": "workspace", "value": {"tabs": [book_id], "active": book_id}})
        self.start("scroll")
        self.wait_text("Some bold and italic text.")
        self.move(560, 420)
        self.wheel(16)
        time.sleep(.6)
        before = self.reading_pixels()
        self.capture("scrolled")
        self.quit()
        books, = self.driver({"op": "books"})
        location = books[0]["location"]
        self.assertTrue(location["anchor"].startswith("block-"))
        self.assertGreater(location["fraction"], 0)
        self.start("resume")
        self.wait_text("Paragraph", psm=11)
        time.sleep(.25)
        self.capture("resumed")
        self.assertEqual(self.reading_pixels(), before)
        self.quit()

    def test_epub_webview_styles_and_chapters(self):
        requests = []

        class Probe(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                requests.append(self.path)
                self.send_response(204)
                self.end_headers()

        server = http.server.HTTPServer(("127.0.0.1", 0), Probe)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        book = self.root / "styled.epub"
        epub(book)
        with zipfile.ZipFile(book) as archive:
            entries = {name: archive.read(name) for name in archive.namelist()}
        entries["OPS/book.opf"] = entries["OPS/book.opf"].decode().replace(
            "</manifest>", '<item id="css" href="styles/book.css" media-type="text/css"/></manifest>')
        entries["OPS/styles/book.css"] = '''
            h1 { font: bold 32px sans-serif; }
            h1::before { content: "Publisher layout"; }
            a { position: absolute; top: 120px; left: 50px; font: 22px sans-serif; }
            html { background: white url(../cover.png) no-repeat right top; }
            body { background-color: white; color: black; }
        '''
        entries["OPS/one.xhtml"] = f'''<html xmlns="http://www.w3.org/1999/xhtml">
            <head><link rel="stylesheet" href="styles/book.css"/></head>
            <body><h1 id="p30"></h1><a href="two.xhtml#second">Next chapter</a>
            <script>document.body.remove()</script>
            <img src="http://127.0.0.1:{server.server_port}/external.png" alt=""/></body></html>'''
        with zipfile.ZipFile(book, "w") as archive:
            for name, data in entries.items():
                archive.writestr(name, data)
        _, books = self.driver({"op": "import", "paths": [str(book)]}, {"op": "books"})
        book_id = books[0]["id"]
        self.driver({"op": "workspace", "value": {"tabs": [book_id], "active": book_id}})
        self.start("styled")
        self.wait_text("Publisher layout", psm=11)
        self.capture("styled")
        pixel = self.run_command("magick", "png:-", "-depth", "8", "rgb:-",
                                 input=self.image("1x1+1040+166")).stdout
        self.assertEqual(tuple(pixel), (100, 110, 145))
        for theme, expected in (("light", (247, 246, 242)), ("dark", (25, 28, 33))):
            if theme == "dark":
                self.click(1035, 64)
                time.sleep(.3)
            self.capture(theme)
            for x in (40, 540):
                paper = self.run_command("magick", "png:-", "-depth", "8", "rgb:-",
                                         input=self.image(f"1x1+{x}+150")).stdout
                self.assertEqual(tuple(paper), expected)
        self.click(184, 63)
        self.wait_text("The end.", psm=11)
        self.click(149, 63)
        self.wait_text("Publisher layout", psm=11)
        self.click(90, 217)
        self.wait_text("The end.", psm=11)
        self.quit()
        books, = self.driver({"op": "books"})
        self.assertEqual(books[0]["location"]["href"], "/OPS/two.xhtml")
        self.assertEqual(books[0]["location"]["anchor"], "second")
        self.assertEqual(requests, [])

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
        self.assertEqual(settings["epub"]["size"], 20.0)
        location = next(book["location"] for book in books if book["id"] == ids["epub"])
        self.assertEqual(location, {"format": "epub", "href": "/OPS/one.xhtml", "anchor": "p30",
                                    "view": dict(settings["epub"], size=22)})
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

    def test_toolbar_switches_show_destination(self):
        self.prepare_books()
        self.start("toolbar")

        def hint(x, name):
            self.move(550, 60)
            time.sleep(.2)
            background, toolbar = self.run_command(
                "magick", "png:-", "-format", f"%[pixel:p{{{x - 11},60}}] %[pixel:p{{550,60}}]", "info:",
                input=self.image("1100x86+0+0"),
            ).stdout.split()
            with self.subTest(name=name):
                self.assertEqual(background, toolbar, "切换按钮不应保留选中底色")
            self.move(x, 63)
            time.sleep(.75)
            self.capture(name)
            return self.run_command(
                "magick", "png:-", "-colorspace", "gray", "-threshold", "50%", "-depth", "8", "gray:-",
                input=self.image(f"72x16+{x - 36}+19"),
            ).stdout

        to_list = hint(113, "to-list")
        self.click(113, 63)
        to_cards = hint(113, "to-cards")
        to_dark = hint(1035, "to-dark")
        self.click(1035, 63)
        to_light = hint(1035, "to-light")
        self.assertTrue(to_list != to_cards, "切换书架布局后提示应更新")
        self.assertTrue(to_dark != to_light, "切换明暗主题后提示应更新")
        self.quit()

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
