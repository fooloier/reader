---
name: verify-reader
description: 验证 Reader 的 NSH 桌面窗口、书库、PDF 和 EPUB 阅读、翻译与查词、设置及恢复。修改用户交互或需要运行证据时使用。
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

脚本按用例需要增量构建 Reader、书库驱动和 Wayland 输入工具。只改测试脚本、重复验证同一构建时，可加 `--skip-build`。Rust 源码、依赖、工具链或构建选项变动后让脚本重新构建。

用 `python3 .agents/skills/verify-reader/scripts/verify.py doctor` 检查桌面工具、英文识别数据、Cargo 元数据和已有构建产物。它不构建或检查产物是否最新，也不启动 Sway。构建前用 `rustc --version` 核对 [Cargo.toml](../../../Cargo.toml) 的 `rust-version`。若 Sway 启动失败，检查证据目录下的 `*-sway.log` 和运行环境是否允许创建 Wayland 套接字。

专项验证默认省去额外截图。需要检查外观时加 `--screenshots`，整层运行可用 `--no-screenshots` 关闭额外截图。断言用图和原有失败诊断不受开关影响。

## 扩大验证范围

```sh
python3 .agents/skills/verify-reader/scripts/verify.py integration
python3 .agents/skills/verify-reader/scripts/verify.py ui
```

完整回归见[测试入口](../../../tests/README.md)。同一构建已经覆盖的用例无需再跑一次。

UI 模式需要[测试入口](../../../tests/README.md)列出的 Linux 依赖。每个用例在独立的无头 Sway 会话中启动启用 `test-support` 的 Reader，确认窗口使用原生 Wayland。通过虚拟键盘和指针操作正文、工具栏和系统选择器，用 grim 截图。翻译用例使用本地夹具服务。

Integration 通过 `reader-driver` 检查真实书库和源文件。需要验证重启恢复时，先从窗口关闭或退出，再通过独立进程检查磁盘，并重新打开窗口核对显示位置。

## 证据

每轮在 `target/verification/<时间>-<模式>/` 归档命令、日志、退出码、提交号和生成的证据文件。检查 `transcript.log` 和 `exit-code.txt`。UI 用例还保留各进程日志和本次请求的截图。测试使用临时目录，结束后保留证据目录。串行运行验证，避免共享测试产物互相覆盖。
