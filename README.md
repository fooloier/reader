# Reader 阅读器

Reader 是一款本地原生的桌面电子书阅读器，支持 **PDF** 与 **EPUB**。它把书籍收纳在统一书架中，支持多标签同时阅读，并自动记住每本书的阅读位置与排版偏好。

应用基于 Rust 与 [Longbridge NSH](https://github.com/longbridge/nsh) 构建，提供浅色与深色双主题，覆盖 Linux、macOS 与 Windows 桌面环境。

## 核心特性

- **统一书架**：支持导入单个文件或递归导入文件夹，自动提取封面、书名、作者与出版信息并跳过重复内容。提供卡片和可调列宽的列表两种视图，支持重命名与删除。
- **多标签与断点续读**：像浏览器一样在多本书之间自由切换；关闭窗口时自动保存打开的标签与阅读位置，下次打开继续阅读。
- **PDF 阅读**：支持连续滚动、翻页、书内目录跳转、缩放（`Ctrl` + 滚轮或工具栏按钮）以及适合宽度 / 整页显示；支持跨页拖选文字并复制。每本 PDF 单独记住缩放与适应模式。
- **EPUB 阅读**：原生重排，支持目录与正文链接跳转；可按书籍独立调整字体、字号、行距、段距与正文宽度，并实时预览。
- **划词翻译**：选中 PDF 或 EPUB 正文后，通过浮动按钮或快捷键将所选内容翻译为简体中文。跨页选中 PDF 时会自动过滤页码、页眉页脚与页底脚注，译文会在本地缓存以便复用。
- **明暗主题**：支持浅色与深色模式，一键切换。

## 下载与运行

### 下载预构建版本（Linux amd64）

在仓库的 Releases 页面下载 `reader-linux-amd64.tar.gz`，解压后直接启动：

```sh
tar -xzf reader-linux-amd64.tar.gz
./Reader/Reader
```

预构建版本基于 Ubuntu 24.04 构建，需要桌面图形会话（Linux 使用原生 Wayland）与兼容的 GTK 4.14 及以上运行库。阅读中文书籍建议安装 Noto CJK 等中文字体。

### 从源码运行

需要 Rust 工具链（版本由 [rust-toolchain.toml](rust-toolchain.toml) 指定）和桌面图形环境；Linux 下需额外安装 GTK 4.14+ 及相关开发库。

使用 Cargo 运行或构建发布版本：

```sh
# 开发运行
cargo run --locked --bin reader

# 构建优化版本
cargo build --locked --release --bin reader
./target/release/reader
```

也可以配合 [NSH CLI](mise.toml) 启动开发窗口（修改代码后自动重编译）：

```sh
mise install github:longbridge/nsh
nsh run
```

## 常用快捷键

Linux 与 Windows 使用 `Ctrl`，macOS 使用 `Cmd`：

| 快捷键 | 操作 |
| --- | --- |
| `Ctrl+O` | 导入文件 |
| `Ctrl+Shift+O` | 导入文件夹 |
| `Ctrl+W` | 关闭当前书籍标签 |
| `Ctrl+,` | 打开 / 关闭设置 |
| `←` / `→`、`PageUp` / `PageDown` | 上一页或章 / 下一页或章 |
| `Ctrl+C` | 复制选中文字 |
| `Ctrl+Shift+T` | 将选中文字翻译为简体中文 |
| `Esc` | 关闭侧栏或弹层 |

## 数据与隐私

- **不改动原始文件**：导入书籍时 Reader 会保存独立托管副本，在书架中重命名或删除书籍不会影响原文件。若托管副本缺失，重新导入原书即可恢复，并保留原有书名与阅读进度。
- **按需联网翻译**：划词翻译仅在你主动点击翻译按钮或按下翻译快捷键时，通过 HTTPS 将所选文字发送到哔哩哔哩 Index-Translate 公共接口，不会上传书籍文件。本地译文缓存可在“设置”中随时清除。

## 当前不支持

Reader 聚焦于简洁的本地 PDF / EPUB 阅读体验，目前不提供：

- TXT 等其他格式、固定版式 EPUB、加密 PDF 密码输入
- OCR、全文搜索、书架分类与筛选、个人书签编辑与批注
- 出版社任意复杂 CSS 还原，以及 PDF 深色反色渲染

## 参与开发

- 协作约定：[AGENTS.md](AGENTS.md)
- 源码导航：[docs/architecture.md](docs/architecture.md)
- 界面与动效设计：[DESIGN.md](DESIGN.md)
- 测试与验证：[tests/README.md](tests/README.md)

反馈问题时请附上复现步骤、文件格式与系统环境；如需提供样本文件，请先移除其中的私人信息。

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
