# 0182 - 同步 AGENTS 仓库状态措辞

## 背景

README 最近已经从“Phase 1 骨架 / 最小 CLI”这类早期措辞，更新为更准确的当前实现状态。但 `AGENTS.md` 里仍然写着：

- 平台骨架与策略快速演进阶段
- `crates/tools` 只有 shell / filesystem / search tools

这两句话不会直接影响构建，但 `AGENTS.md` 是后续 agent 进入仓库时最先读的协作规则。如果它的项目状态比 README 更旧，后续 agent 容易继续沿用旧判断。

## 改动

这次只更新 `AGENTS.md`：

- 把“平台骨架”改成“平台底座”，避免低估当前 runtime / session / trace / brains / CLI 已落地的能力
- 在 `crates/tools` 导航里补上 reserved `web` stub，和 README 当前工具状态保持一致

没有改源码和 README。

## 入门补充：README 和 AGENTS 的职责不同

README 面向用户和贡献者，解释项目能力与使用方式。

AGENTS.md 面向后续 coding agent，约束工作边界和协作习惯。它不需要重复 README 的全部细节，但关键状态不能矛盾，否则 agent 会在错误前提下规划工作。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
agents = Path("AGENTS.md").read_text()
assert "平台底座与策略快速演进阶段" in agents
assert "reserved web stub" in agents
assert "平台骨架与策略快速演进阶段" not in agents
PY
```

## 未覆盖项

- 没有改 README
- 没有改工具实现
- 没有实现 web tool
