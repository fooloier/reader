# 验证入口

在仓库根目录执行。先用 `rustc --version` 核对 [Cargo.toml](../Cargo.toml) 的 `rust-version`。如果本机的 [`stable` 工具链](../rust-toolchain.toml) 版本偏旧，可用 `rustup toolchain list` 查看已安装的版本，选择符合要求的版本并在当前终端导出 `RUSTUP_TOOLCHAIN`。这样 Python 脚本调用 Cargo 时也会使用该版本。

## 局部验证

[测试脚本](run.py) 支持 `unit`、`integration` 和 `ui`，可组合选择。先列出匹配的用例，再执行。多次指定 `-k` 时，匹配任意一个片段即可。

```sh
python3 tests/run.py ui --list
python3 tests/run.py ui -k reading_wheel
```

需要对照界面时，加 `--screenshots` 保存额外截图。直接运行测试脚本会将日志和截图写入 `target/test-results/`，下次运行可能覆盖同名文件。需要按轮次保留证据时，使用[验证技能](../.agents/skills/verify-reader/SKILL.md)中的 `verify.py`。手动补验步骤见[功能地图](../.agents/skills/verify-reader/features/README.md)。

## 完整回归

```sh
cargo test --locked --workspace --all-targets --features test-support
python3 tests/run.py
```

第一条命令运行工作区的 Rust 测试。第二条命令按需增量构建测试程序，再运行全部 Python 测试层。两条命令都通过后，检查[桌面用例](ui/test_production.py)生成的相关截图。

## 运行环境

- 桌面用例在 Linux 上启动隔离的无头 Sway 会话，通过原生 Wayland 操作 Reader。使用普通用户运行，无需正在运行的桌面。准备 GTK 4.14 及以上、WebKitGTK 6.0 开发库、Sway、grim、xkbcli、wl-clipboard、ImageMagick 7、Tesseract 英文数据及中文字体。
- 测试书籍、应用数据和剪贴板均与个人桌面隔离。翻译测试使用本地服务，默认跳过公网连通性检查。
- 如果 Sway 报 `Unable to open wayland socket`，检查运行环境是否允许创建 Wayland 套接字。若翻译测试在启动本地服务时遇到权限错误，检查是否允许监听本机回环地址。
