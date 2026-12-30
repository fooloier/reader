# 验证入口

在仓库根目录执行。局部改动先列出用例，再按名称片段筛选。

```sh
python3 tests/run.py ui --list
python3 tests/run.py ui -k reading_wheel
```

完整回归使用以下命令。

```sh
cargo test --locked --workspace --all-targets --features test-support
python3 tests/run.py
```

`tests/run.py` 支持 `unit`、`integration` 和 `ui`，可组合选择。默认由 Cargo 增量构建所需二进制。桌面用例在 Linux 上启动隔离的无头 Sway 会话，通过原生 Wayland 操作 Reader。无需正在运行的桌面。请用普通用户运行，准备 GTK 4.14 及以上、WebKitGTK 6.0 开发库、Sway、grim、xkbcli、wl-clipboard、ImageMagick 7、Tesseract 英文数据及中文字体。测试书籍、应用数据和剪贴板均与个人桌面隔离。

查看 [验证技能](../.agents/skills/verify-reader/SKILL.md)的模式与证据归档说明，以及 [功能地图](../.agents/skills/verify-reader/features/README.md)。
