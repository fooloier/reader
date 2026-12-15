---
name: verify-reader
description: 验证 Reader 的 NSH 桌面窗口、书库、PDF 和 EPUB 阅读、设置及恢复。修改用户交互或需要运行证据时使用。
---

# Reader 验证

在仓库根目录执行。按 [项目验证范围](../../../AGENTS.md#验证范围)和[功能地图](features/README.md)选择用例。

## 局部验证

```sh
python3 .agents/skills/verify-reader/scripts/verify.py ui --list
python3 .agents/skills/verify-reader/scripts/verify.py ui -k reading_wheel
python3 .agents/skills/verify-reader/scripts/verify.py ui -k epub_anchor --screenshots
```

支持 `unit`、`integration` 和 `ui`。`--list` 只列出用例，不构建或运行。`-k` 匹配完整用例名中的片段，重复指定时匹配任意一个即可。没有匹配项会报错。省略 `-k` 跑所选层的全部用例。

脚本按用例需要增量构建驱动程序和 Reader。只改测试脚本、重复验证同一构建时，可加 `--skip-build`。Rust 源码、依赖、工具链或构建选项变动后让脚本重新构建。仅排查构建环境时使用 `python3 .agents/skills/verify-reader/scripts/verify.py doctor`，它只检查文件和 Cargo 元数据。

专项验证默认省去额外截图。需要检查外观时加 `--screenshots`，整层运行可用 `--no-screenshots` 关闭额外截图。断言用图和原有失败诊断不受开关影响。

## 扩大验证范围

```sh
python3 .agents/skills/verify-reader/scripts/verify.py integration
python3 .agents/skills/verify-reader/scripts/verify.py ui
```

完整回归见[测试入口](../../../tests/README.md)。同一构建已经覆盖的用例无需再跑一次。

UI 模式在 Linux 上启动生产 `reader`，使用隔离 Xvfb 显示和临时书库。需要 GTK 4.14 及以上、Xvfb、xdotool、xclip、ImageMagick、Tesseract 英文数据及中文字体。测试用窗口输入操作正文、工具栏和系统选择器。翻译用例将请求送到本地夹具服务。环境不支持 Linux X11 时，改为运行当前平台的桌面二进制，并报告实际操作和覆盖范围。

Integration 通过 `reader-driver` 检查真实书库和源文件。需要验证重启恢复时，先从窗口关闭或退出，再通过独立进程检查磁盘，并重新打开窗口核对显示位置。

## 证据

每轮在 `target/verification/<时间>-<模式>/` 归档命令、日志、退出码、提交号和生成的证据文件。检查 `transcript.log` 和 `exit-code.txt`。UI 用例还保留各进程日志和本次请求的截图。测试使用临时目录，结束后保留证据目录。串行运行验证，避免共享测试产物互相覆盖。
