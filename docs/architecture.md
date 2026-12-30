# 源码导航

按问题选择入口。排查 PDF 和 EPUB 共用的阅读行为时，先看[阅读会话](../src/reading/mod.rs)，再看各自的正文视图。

## 启动与书库

| 问题 | 实现入口 | 验证 |
| --- | --- | --- |
| 桌面启动、Wayland 窗口、数据目录 | [NSH 清单](../nsh.json)、[根组件注册](../src/lib.rs)、[Cargo 入口](../src/main.rs)、[窗口](../src/app.rs)、[XDG 路径](../crates/runtime/src/paths.rs) | [窗口与工具链](../tests/unit/test_toolchain.py)、[路径](../tests/unit/test_domain.py) |
| 启动时恢复书库、设置与标签 | [应用 `State::load`](../src/app.rs) → [书库 `Library::load`](../crates/runtime/src/library.rs) → [书籍身份、工作区与设置](../crates/core/src/lib.rs) | [书库集成测试](../tests/integration/test_library.py)、[退出与恢复](../.agents/skills/verify-reader/features/persistence.md) |
| 导入、恢复托管副本、重命名、删除 | [书架操作](../src/shelf.rs)、[应用 `State::change_books`](../src/app.rs) → [后台任务](../crates/runtime/src/service.rs) → [书库](../crates/runtime/src/library.rs)、[格式校验与封面](../crates/runtime/src/formats.rs) | [导入与书库管理](../.agents/skills/verify-reader/features/library.md)、[书库集成测试](../tests/integration/test_library.py) |
| 书架顺序、标签切换、状态栏 | [书单、标签与状态栏](../src/app.rs)、[最近打开顺序 `record_open`](../crates/runtime/src/library.rs)、[卡片与列表](../src/shelf.rs) | [书架操作](../.agents/skills/verify-reader/features/shelf.md)、[桌面用例](../tests/ui/test_production.py) |

## 阅读与界面

| 问题 | 实现入口 | 验证 |
| --- | --- | --- |
| 按书保存位置和排版、退出重试 | [阅读会话 `Reading::new` 与 `record`](../src/reading/mod.rs) → [应用 `State::record` 与 `quit`](../src/app.rs) → [书库读写](../crates/runtime/src/library.rs)、[位置与设置校验](../crates/core/src/lib.rs) | [退出与恢复](../.agents/skills/verify-reader/features/persistence.md)、[桌面用例](../tests/ui/test_production.py) |
| 工具栏、快捷键、设置与主题 | [窗口工具栏与快捷键](../src/app.rs)、[阅读工具栏](../src/reading/mod.rs)、[设置](../src/settings.rs)、[基础控件](../src/ui/mod.rs)、[主题](../src/ui/theme.json) | [桌面设计](../DESIGN.md)、[桌面用例](../tests/ui/test_production.py) |
| 书签列表、当前位置与跳转 | [目录与跳转](../src/reading/mod.rs)、[书签列表](../src/ui/bookmarks.rs)、[PDF 目录与链接](../src/reading/pdf/outline.rs)、[EPUB 锚点定位](../crates/runtime/src/epub.rs) | [PDF 阅读](../.agents/skills/verify-reader/features/pdf.md)、[EPUB 阅读](../.agents/skills/verify-reader/features/epub.md) |
| 正文滚轮与触摸板 | [PDF 滚动](../src/reading/scroll.rs)、[PDF 缩放](../src/reading/pdf/mod.rs)、[EPUB 输入](../src/reading/epub.rs)、[章节内滚动](../src/reading/epub.js) | [桌面用例](../tests/ui/test_production.py) |
| EPUB 解析、排版与书内资源 | [章节解析](../crates/runtime/src/epub.rs) → [正文标记与资源](../crates/runtime/src/epub/web.rs) → [WebView 与样式](../src/reading/epub.rs) → [章节内交互](../src/reading/epub.js) | [书库集成测试](../tests/integration/test_library.py)、[EPUB 阅读](../.agents/skills/verify-reader/features/epub.md) |
| PDF 页面显示与封面 | [可见页与缩放](../src/reading/pdf/mod.rs) → [页面渲染任务](../src/reading/pdf/raster.rs) → [正文与封面共用的 `render_pdf_page`](../crates/runtime/src/formats.rs) | [PDF 阅读](../.agents/skills/verify-reader/features/pdf.md)、[封面恢复](../tests/integration/test_library.py) |
| PDF 选区、跨页复制与正文过滤 | [拖选与释放](../src/reading/pdf/mod.rs) → [文字提取与高亮](../src/reading/pdf/text.rs) → [完整选文与翻译正文](../src/reading/pdf/body.rs) | [文字与跨页选区测试](../src/reading/pdf/text.rs)、[PDF 阅读](../.agents/skills/verify-reader/features/pdf.md) |
| 选区翻译、查词、重试与缓存 | [选区快照与浮层](../src/reading/translation.rs)、[单词与上下文](../src/reading/translation/word.rs)、[翻译服务与缓存](../crates/runtime/src/translation.rs)、[提示词与结果解析](../crates/runtime/src/translation/query.rs) | [翻译服务测试](../crates/runtime/src/translation.rs)、[桌面用例](../tests/ui/test_production.py) |

构建依赖见[工作区清单](../Cargo.toml)和[锁文件](../Cargo.lock)。运行检查见[验证入口](../tests/README.md)，了解取舍见[决策背景](decisions.md)。
