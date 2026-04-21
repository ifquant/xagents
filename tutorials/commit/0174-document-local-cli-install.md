# 0174 - 补充本地 CLI 安装入口

## 背景

上一轮已经把 README 后半段高级示例统一成实际 binary 名 `xagents-cli`，但 README 前面的 quick-start 主要展示的是源码树内运行方式：

```bash
cargo run -p xagents-cli -- ...
```

这两种方式都正确，但缺少中间说明：如果用户想直接运行 `xagents-cli ...`，需要先安装本地 binary。否则读者可能知道命令名，却不知道怎么从当前 workspace 得到这个命令。

## 改动

这次只更新 README 的快速开始部分：

- 说明源码树内试用可以继续使用 `cargo run -p xagents-cli -- ...`
- 增加本地安装命令 `cargo install --path crates/cli --locked`
- 明确安装后的命令名是 `xagents-cli`

没有改 Cargo manifest，也没有新增 install script。

## 入门补充：`cargo run` 和 `cargo install` 的区别

`cargo run -p xagents-cli -- ...` 适合在源码树内开发和测试，它会从 workspace 直接编译并运行。

`cargo install --path crates/cli --locked` 会把 binary 安装到 Cargo 的 bin 目录。之后只要这个目录在 `PATH` 里，就可以直接运行：

```bash
xagents-cli --help
```

这两种方式面向不同使用场景，不应该混在同一个示例里假装完全等价。

## 验证

本提交本地验证：

```bash
cargo fmt --check
tmp=$(mktemp -d)
cargo install --path crates/cli --root "$tmp/install" --debug --locked
"$tmp/install/bin/xagents-cli" --help
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "cargo install --path crates/cli --locked" in readme
assert "xagents-cli --help" in readme
assert "cargo run -p xagents-cli -- ..." in readme
PY
```

## 未覆盖项

- 没有新增 `xagents` binary alias
- 没有改 Cargo package metadata
- 没有改 CLI 行为
