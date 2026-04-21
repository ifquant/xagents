# 0180 - 刷新 README 当前状态措辞

## 背景

README 顶部仍然写着：

- Phase 1 骨架
- 最小 CLI
- 最小闭环

这些说法在项目早期是准确的，但现在已经偏保守。当前仓库已经有可运行的 `xagents-cli`、profile 装配、planner routing、session trace summary、trace-search、delegation contract、typed resume signals 和 CI/package 验证门。

继续把顶部状态描述成“最小骨架”会误导新读者，让他们低估当前实现范围。

## 改动

这次只更新 README 顶部状态措辞：

- `当前已经落地的是 Phase 1 骨架` 改成 `当前已落地的实现包括`
- `最小 CLI` 改成 `可运行的 xagents-cli`
- `最小闭环` 改成 `基础闭环`

这些改动不宣称系统已经成熟，只是避免用早期 bootstrap 语言描述当前实现。

## 入门补充：为什么保留“基础闭环”

`Coordinator -> Worker -> Tool -> Merge -> Session Persist` 已经不是只有演示意义的空壳，但它仍然是平台底座，不是完整产品闭环。

所以这里用“基础闭环”比“最小闭环”更准确：它说明闭环已经真实可运行，同时保留后续继续增强 runtime、provider、daemon 和 UI 的空间。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "当前已落地的实现包括" in readme
assert "可运行的 `xagents-cli`" in readme
assert "基础闭环" in readme
assert "Phase 1 骨架" not in readme
assert "最小 CLI" not in readme
PY
```

## 未覆盖项

- 没有改 CLI 行为
- 没有改 runtime / session / brains 代码
- 没有重新定义项目 roadmap
