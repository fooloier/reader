---
name: verify-reader
description: 验证 Reader 的 NSH 桌面窗口、书库、PDF 和 EPUB 阅读、设置及恢复。修改用户交互或需要运行证据时使用。
---

# Reader 验证

在仓库根目录执行。按 [功能地图](features/README.md)选择实际入口。

## 构建和检查

```sh
cargo build --locked --workspace --all-targets --features test-support
python3 .agents/skills/verify-reader/scripts/verify.py doctor
```

Doctor 检查二进制和 Cargo 元数据。以本轮构建成功确认二进制包含当前改动。

## 驱动窗口与检查磁盘

```sh
python3 .agents/skills/verify-reader/scripts/verify.py ui
python3 .agents/skills/verify-reader/scripts/verify.py integration
```

UI 模式在 Linux 上启动生产 `reader`，使用隔离 Xvfb 显示和临时书库。需要 GTK 4.14 及以上、Xvfb、xdotool、xclip、ImageMagick、Tesseract 英文数据及中文字体。测试用窗口输入操作正文、工具栏和系统选择器。翻译用例将请求送到本地夹具服务。环境不支持 Linux X11 时，改为运行当前平台的桌面二进制，并报告实际操作和覆盖范围。

Integration 通过 `reader-driver` 检查真实书库和源文件。需要验证重启恢复时，先从窗口关闭或退出，再通过独立进程检查磁盘，并重新打开窗口核对显示位置。

## 证据

每轮在 `target/verification/<时间>-<模式>/` 归档命令、日志、退出码、提交号和生成的证据文件。检查 `transcript.log` 和 `exit-code.txt`。UI 用例还生成窗口截图与各进程日志。测试使用临时目录，结束后保留证据目录。串行运行验证，避免共享测试产物互相覆盖。
