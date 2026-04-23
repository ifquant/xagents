# 0427 - 刷新主线计划状态

## 背景

Phase 4 closeout 提交后，主计划顶部还有一段旧状态：它仍然把“还没有运行中 compaction checkpoint”写成当前最大缺口。

这已经不符合现在的代码和提交历史。`0e9dbe0` 已经把运行中 compaction checkpoint 接进 runtime 主循环，后续 `659e24f`、`2af9823`、`5ef9b2d` 也分别完成了 resume / continue 边界、tool orchestration 信号收口和被动配套层 closeout。

## 改动

这次只更新 `notes/claude-code-best-mainline-plan.md` 的顶部状态说明：

- 删除 Phase 1 前遗留的“当前最大缺口”描述。
- 改成“当前主线状态”，明确 Phase 1-4 已完成第一轮 runtime 主线收口。
- 写清下一阶段默认不再沿 `protocol/schema` 惯性推进。

## 为什么要单独提交

刚才的 Phase 4 closeout 已经提交，不再 amend。这个修正是文档一致性补丁，单独提交能保留清晰历史：先完成 Phase 4，再修正顶部状态摘要。

## 验证建议

这次没有代码变更，验证重点是文档状态一致性：

```bash
sed -n '25,55p' /Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md
git diff --check -- /Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md /Users/dev/workspace2/agents_research/xagents/tutorials/commit/0427-refresh-mainline-status-after-phase-closeout.md
cargo fmt --check
```
