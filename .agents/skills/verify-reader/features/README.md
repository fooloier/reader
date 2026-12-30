# Reader 功能验证地图

按 [Reader 验证](../SKILL.md)列出并选择相关的[桌面用例](../../../../tests/ui/test_production.py)或[书库用例](../../../../tests/integration/test_library.py)。可用生产版 Reader 补验普通操作。生产版在缓存未命中时会向公共接口发送待译文本，查词时还可能发送标记了所选单词的上下文。核对翻译请求时，请使用启用了 `test-support` 的 Reader，并将 `READER_TEST_TRANSLATION_ENDPOINT` 指向本地翻译夹具。

- [书架与显示](shelf.md)
- [导入与书库管理](library.md)
- [EPUB 阅读](epub.md)
- [PDF 阅读](pdf.md)
- [翻译、查词与缓存](translation.md)
- [退出与恢复](persistence.md)
