# 0187 刷新 CLI help 的状态描述

## 背景

README 已经不再把当前仓库描述为早期的“最小骨架”。现在仓库已经有可运行的 CLI、profile 装配、session persistence、trace summary、trace-search、delegation contract 和 typed resume signals。

但 `xagents-cli --help` 的第一行仍然写着：

```text
Minimal Rust multi-agent runtime CLI
```

这和当前实现状态不一致，也会让第一次从 help 进入项目的人低估 CLI 的能力范围。

## 本次修改

- 将 CLI help about 从 `Minimal Rust multi-agent runtime CLI` 改为 `Rust multi-agent runtime CLI`
- 扩展已有 help 回归测试，确保不会重新出现旧的 `Minimal` 描述

## 取舍

这里没有把 about 改成很长的营销描述。CLI help 的第一行应该短、稳定、准确；详细能力仍然放在 README 和 trace/query 文档里。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
cargo run -q -p xagents-cli -- --help
```

