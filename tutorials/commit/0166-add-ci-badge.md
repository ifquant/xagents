# 0166 - 在 README 显示 CI 状态

## 背景

前几轮已经把 `xagents` 的本地质量门固化进 `.github/workflows/ci.yml`，并在 README 里补充了本地执行命令。但仓库首页还看不到 CI 当前状态。

对协作者来说，README 顶部的 badge 是最快的入口信号：不需要点进 Actions 页面，就能知道主分支最近一次质量门是否通过。

## 改动

这次只在 README 标题下新增 GitHub Actions badge：

```markdown
[![CI](https://github.com/ifquant/xagents/actions/workflows/ci.yml/badge.svg)](https://github.com/ifquant/xagents/actions/workflows/ci.yml)
```

它指向当前仓库的 `ci.yml` workflow，和上一轮新增的 CI 文件路径保持一致。

## 入门补充：badge 不是装饰

CI badge 的价值不是“好看”，而是把质量状态变成默认可见信息。尤其在多人或多 agent 协作时，它可以帮助后来者快速判断：

- 当前主线是否健康
- 最近提交是否破坏了质量门
- 是否应该先查 CI 再继续叠加改动

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "actions/workflows/ci.yml/badge.svg" in readme
assert "actions/workflows/ci.yml" in readme
PY
```

## 未覆盖项

- 没有改 CI workflow
- 没有改 Cargo 或 Rust 代码
- 没有实际触发远端 GitHub Actions
