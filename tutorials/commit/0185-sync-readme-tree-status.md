# 0185 - 同步 README 目录树状态措辞

## 背景

最近 README 和 AGENTS 都在持续同步当前仓库事实。AGENTS 里已经把 `crates/tools` 描述成：

- built-in shell/filesystem/search tools
- reserved web stub

但 README 目录树仍然写的是普通 `web stub`，没有强调它是预留入口。同时 runtime 目录注释还写“最小执行链路”，和 README 顶部刚更新过的“基础闭环 / 当前已落地实现”措辞不一致。

## 改动

这次只更新 README 的目录树：

- `runtime` 注释从“最小执行链路”改成“执行编排链路”
- `tools` 注释补成 `shell/filesystem/search + reserved web stub`

没有改源码、AGENTS 或工具行为。

## 入门补充：目录树不是完整实现说明

README 目录树的作用是帮助新读者快速定位模块，不需要展开所有行为细节。但它应该避免使用已经过时的阶段性措辞，例如“最小”，也应该避免让 `web` stub 看起来像已经可执行的网络工具。

详细行为仍然以后续 `runtime` / `tools` 小节为准。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "执行编排链路" in readme
assert "reserved web stub" in readme
assert "最小执行链路" not in readme
PY
```

## 未覆盖项

- 没有改 AGENTS
- 没有改 runtime 代码
- 没有实现 web tool
