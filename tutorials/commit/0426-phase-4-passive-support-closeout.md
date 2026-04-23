# 0426 - Phase 4 被动配套层收口

## 背景

这次不是继续加能力，而是把 `claude-code-best` 主线对齐计划里的 Phase 4 收口。

Explorer audit 的结论很直接：Phase 1-3 已经把真正需要的 runtime / session / tool surfaces 落地了，所以 Phase 4 不应该再反向制造新的 downstream 契约。换句话说，这一轮的重点是“确认哪些不用做”，而不是再开一条 schema/query 扩张线。

## 主要目标

- 把 Phase 4 checklist 标成完成，并写清每一项的理由。
- 明确本轮只做被动配套收口，不新增 `protocol/schema` 下游契约。
- 明确本轮不改 `cli` / README，因为现有暴露面已经覆盖 Phase 1-3 的主线行为。
- 留下一篇中文教程，说明为什么没有做 downstream schema/query expansion。

## 结论

Phase 4 的正确动作不是继续加新维度，而是承认主线已经足够：

- `runtime` / `session` / `tool` 的核心行为已经有对应 surface。
- 这次没有新的 first-class contract 需要下沉到 `protocol/schema`。
- 这次也没有新的用户入口或可见性需求需要补到 `cli` / README。

所以这轮只做 closeout，不做扩张。

## 本轮收口

- 在 `notes/claude-code-best-mainline-plan.md` 把 Phase 4 checklist 全部标成完成。
- 每条 checklist 都补了简短理由，说明它是基于已落地主线行为的被动配套，而不是新增主线。
- 额外写明 Phase 4 已完成收口，不再对 `protocol/schema`、`cli`、README 做无主线来源的扩张。

## 为什么不扩 downstream schema/query

这件事的关键是边界，不是“能不能再加一点查询能力”。

如果没有新的主线行为，继续扩 `schema` 或 query 维度只会制造三类问题：

1. 契约先涨了，行为还没涨，后续会出现文档和实现不一致。
2. query 维度变多了，但没有实际消费者，最后只剩展示噪音。
3. downstream 变复杂了，反而掩盖了 Phase 1-3 已经完成的真实能力。

因此 explorer audit 的收口结论是：保持现有 surface，避免无来源扩张。

## 验证建议

这次没有代码变更，所以验证重点是文档一致性：

```bash
sed -n '120,175p' /Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md
sed -n '1,220p' /Users/dev/workspace2/agents_research/xagents/tutorials/commit/0426-phase-4-passive-support-closeout.md
```

如果后续真的出现新的 runtime/session/tool 主线行为，再考虑是否需要补 `protocol/schema`、`cli` 或 README。

## 未覆盖项

- 没有新增 `protocol/schema` 的任何字段或 query 维度。
- 没有修改 `cli`。
- 没有修改 README。
- 没有改动任何代码文件。
