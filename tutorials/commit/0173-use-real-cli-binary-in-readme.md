# 0173 - 统一 README 高级示例的 CLI 命令名

## 背景

README 前面的 quick-start 一直使用源码树内可直接运行的形式：

```bash
cargo run -p xagents-cli -- ...
```

但后半段 trace / trace-search 高级示例使用的是 `xagents ...`。当前 crate 的实际 package / binary 名是 `xagents-cli`，仓库里没有配置一个名为 `xagents` 的 binary。因此读者直接复制后半段命令时，很可能遇到“命令不存在”，而不是进入 trace 查询。

## 改动

这次只更新 README：

- 把后半段高级 trace 示例统一成 `xagents-cli trace ...`
- 把 trace-search 示例统一成 `xagents-cli trace-search ...`
- 补一句说明：如果在源码树内运行，可以把 `xagents-cli` 替换成 `cargo run -p xagents-cli --`

没有改 Cargo manifest，也没有新增 binary alias。

## 入门补充：为什么不直接新增 `xagents` alias

新增 binary alias 会改变 Cargo target 面，也可能影响 `cargo run -p xagents-cli -- ...` 的默认行为或让后续 package 验证多出一个入口。当前问题只是 README 示例命令名不准确，因此先用文档同步解决，风险最低。

如果以后产品上决定正式使用 `xagents` 作为命令名，再单独做 manifest / release 层面的改动会更清晰。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "xagents trace " not in readme
assert "xagents trace-search" not in readme
assert "xagents-cli trace-search --path knowledge" in readme
assert "cargo run -p xagents-cli --" in readme
PY
```

## 未覆盖项

- 没有改 Cargo binary target
- 没有新增 shell alias 或 install 脚本
- 没有改 CLI 行为
