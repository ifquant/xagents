# 0302 覆盖旧 CoordinatorPlanned 事件 replay

## 背景

`CoordinatorPlanned.non_consuming_resumed` 是后来增加的布尔字段，用来区分普通 planner turn 和“不消耗 planner round 的 resumed status check”。

core 层已经确认旧 JSON 缺失该字段时默认回落为 `false`。但真正的兼容边界仍然是 session JSONL replay：旧事件日志会先被 `FileSessionStore::resume(...)` 读回，再进入 trace node / summary 格式化。

## 本次修改

- 新增 `resume_accepts_legacy_coordinator_planned_without_non_consuming_resumed`。
- 测试直接写入旧格式 `CoordinatorPlanned` JSONL 事件。
- 断言 `resume(...)` 后该字段默认为 `false`，并且 trace 描述里明确显示 `non_consuming_resumed=false`。

## 设计原则

默认值兼容不应只停在类型反序列化层。只要字段会影响 trace 或 query 语义，就应该至少有一条从旧事件日志到展示层的 replay 覆盖。

这次只补测试，不改变 runtime 或 trace 逻辑。

## 验证

```bash
cargo test -p xagents-session resume_accepts_legacy_coordinator_planned_without_non_consuming_resumed
cargo test -p xagents-session --lib
```
