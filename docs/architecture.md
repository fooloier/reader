# 源码导航

按问题选择入口，沿调用与测试读取当前行为。

| 要解决的问题 | 先读实现 | 再读验证 |
| --- | --- | --- |
| 启动、Wayland 窗口、XDG 数据目录 | [NSH 清单](../nsh.json)、[根组件注册](../src/lib.rs)、[Cargo 桌面入口](../src/main.rs)、[应用](../src/app.rs)、[路径](../crates/runtime/src/paths.rs) | [领域与路径测试](../tests/unit/test_domain.py) |
| 书籍身份、位置、设置 | [领域类型](../crates/core/src/lib.rs) | 同文件中的 Rust 测试 |
| 导入、改名、删除、恢复 | [书库](../crates/runtime/src/library.rs)、[格式解析](../crates/runtime/src/formats.rs)、[书架](../src/shelf.rs) | [书库集成测试](../tests/integration/test_library.py) |
| 后台任务、标签、退出保存 | [书库服务](../crates/runtime/src/service.rs)、[应用](../src/app.rs) | [桌面验证](../tests/ui/test_production.py) |
| 书架、工具栏、设置 | [书架](../src/shelf.rs)、[设置](../src/settings.rs)、[基础控件](../src/ui/mod.rs) | [桌面验证](../tests/ui/test_production.py) |
| 正文滚轮与触摸板 | [PDF 滚动](../src/reading/scroll.rs)、[EPUB 输入](../src/reading/epub.rs)、[章节内滚动](../src/reading/epub.js) | [桌面验证](../tests/ui/test_production.py) |
| EPUB 目录、解析与资源 | [阅读会话](../src/reading/mod.rs)、[EPUB 解析](../crates/runtime/src/epub.rs)、[书内资源](../crates/runtime/src/epub/web.rs) | [书库集成测试](../tests/integration/test_library.py)、解析器测试 |
| EPUB 排版、选区与位置恢复 | [WebView 界面](../src/reading/epub.rs)、[章节内交互](../src/reading/epub.js) | [EPUB 验证](../.agents/skills/verify-reader/features/epub.md) |
| PDF 页面、目录、选区 | [PDF 界面](../src/reading/pdf/mod.rs)、[光栅化](../src/reading/pdf/raster.rs)、[文字](../src/reading/pdf/text.rs) | [桌面验证](../tests/ui/test_production.py)、文字测试 |
| 选区翻译、查词与缓存 | [翻译界面](../src/reading/translation.rs)、[单词与上下文](../src/reading/translation/word.rs)、[翻译服务](../crates/runtime/src/translation.rs)、[提示词与结果解析](../crates/runtime/src/translation/query.rs) | [桌面验证](../tests/ui/test_production.py)、翻译服务测试 |
| 构建依赖与特性 | [工作区清单](../Cargo.toml)、[锁文件](../Cargo.lock) | [测试入口](../tests/run.py) |

运行检查使用 [验证技能](../.agents/skills/verify-reader/SKILL.md)。了解历史取舍读 [决策背景](decisions.md)。
