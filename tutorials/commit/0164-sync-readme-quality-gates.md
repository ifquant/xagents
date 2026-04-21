# 0164 - 同步 README 质量门

## 背景

上一轮已经新增 GitHub Actions，把 workspace 的质量门固化为：

- `cargo fmt --check`
- `cargo clippy --all-targets --all-features -- -D warnings`
- `cargo test --all-targets --all-features`
- `cargo doc --no-deps --all-features`
- `cargo package --workspace --locked`

但 README 的“快速开始”仍然只写了 `cargo test`。这会让本地协作者不知道 CI 真正会检查哪些边界，也容易在提交后才发现 clippy、docs 或 package gate 失败。

## 改动

这次只同步 README：

- 保留原来的快速 `cargo test`
- 在其后增加“提交或开 PR 前建议跑完整 workspace 质量门”
- 命令顺序与 `.github/workflows/ci.yml` 保持一致

## 入门补充：README 和 CI 要一起演进

CI 是机器执行的规则，README 是人执行的入口。两者不一致时，最常见的问题是：

- 人只跑 README 里的轻量命令
- CI 跑更严格命令
- PR 上才暴露本地可以提前发现的问题

因此新增或调整 CI gate 后，最好同步 README 的本地验证说明。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
fence = "`" * 3
assert text.count(fence) % 2 == 0
PY
```
