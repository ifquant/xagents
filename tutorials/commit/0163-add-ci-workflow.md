# 0163 - 增加 workspace CI

## 背景

前几轮检修已经把本地质量门收紧到：

- `cargo fmt --check`
- `cargo clippy --all-targets --all-features -- -D warnings`
- `cargo test --all-targets --all-features`
- `cargo doc --no-deps --all-features`
- `cargo package --workspace`

但这些检查只存在于本地执行记录里。仓库一旦有新提交或 PR，如果没有 CI，就只能依赖协作者记得手动跑完整命令。

## 改动

新增：

```text
.github/workflows/ci.yml
```

这个 workflow 在 `push` 和 `pull_request` 上运行，使用 stable Rust，并安装：

- `rustfmt`
- `clippy`

CI 会按顺序执行：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo doc --no-deps --all-features
cargo package --workspace --locked
```

这里使用 `--locked` 是为了让 CI 验证当前提交里的 `Cargo.lock` 就足够构建和打包，而不是在 CI 上悄悄解析出不同依赖版本。

## 入门补充：为什么 package 也放进 CI

`cargo test` 证明源码能在 workspace 里跑，`cargo package` 证明 crate 被打包、解包后仍然能编译。这两个不是同一个边界。

对当前 `xagents` 这种多 crate workspace，`cargo package --workspace` 能提前发现：

- 内部 crate 依赖缺版本
- package metadata 缺失
- 发布包漏文件
- lockfile 中存在 yanked 依赖 warning

因此把 package gate 固化进 CI，可以防止之后又把发布/打包边界改坏。

## 验证

本提交本地验证：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo doc --no-deps --all-features
cargo package --workspace
```

当前环境没有安装 `actionlint`，因此 workflow 语义主要通过 YAML 结构和命令本地可运行性检查。
