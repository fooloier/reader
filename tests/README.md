# 验证入口

在仓库根目录执行。

```sh
cargo test --locked --workspace --all-targets --features test-support
python3 tests/run.py
```

`tests/run.py` 支持 `unit`、`integration` 和 `ui`。桌面用例在 Linux 的独立 Xvfb 窗口中启动生产二进制，需要 GTK 4.14 及以上、Xvfb、xdotool、xclip、ImageMagick 和 Tesseract 英文数据。测试所用书籍与应用数据在临时目录内。

查看 [验证技能](../.agents/skills/verify-reader/SKILL.md)的模式与证据归档说明，以及 [功能地图](../.agents/skills/verify-reader/features/README.md)。
