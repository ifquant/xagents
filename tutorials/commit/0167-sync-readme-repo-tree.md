# 0167 - 同步 README 仓库结构树

## 背景

前几轮已经补齐了 CI workflow、package metadata、profiles 和 workspace 质量门，但 README 的“仓库结构”树还停留在更早的形态，只列出了 `crates/`、`notes/`、`tutorials/commit/` 和原始归档。

这不会影响编译，但会影响新协作者和后续 agent 的第一眼判断：他们可能不知道 `.github/workflows/ci.yml`、`Cargo.toml`、`Cargo.lock` 和 `profiles/` 都是当前仓库的一等入口。

## 改动

这次只同步 README 的结构树，补上：

- `.github/workflows/ci.yml`
- `Cargo.toml`
- `Cargo.lock`
- `profiles/`

没有改变任何命令、代码或 CI 行为。

## 入门补充：结构树要优先列“入口文件”

README 的目录树不是完整 `find` 输出，而是给新人看的地图。最值得列进去的是：

- 构建入口：`Cargo.toml` / `Cargo.lock`
- 质量入口：`.github/workflows/ci.yml`
- 运行配置入口：`profiles/`
- 主要源码目录：`crates/`

这样读者能更快知道“从哪里构建、从哪里验证、从哪里改代码”。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
for needle in [".github/workflows/ci.yml", "Cargo.toml", "Cargo.lock", "profiles/"]:
    assert needle in readme
PY
```

## 未覆盖项

- 没有改 CI workflow
- 没有改 Cargo manifest
- 没有改 Rust 代码
