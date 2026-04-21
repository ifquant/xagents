# 0300 覆盖旧 DelegationResult 事件 replay

## 背景

`DelegationResult.critic_notes` 是新增的诊断字段。core 层已经确认旧 JSON 缺少它时会默认成空数组。

但旧数据真正进入系统的路径通常不是直接反序列化 `DelegationResult`，而是 `FileSessionStore::resume(...)` 读取 events JSONL，然后恢复 `ExecutionEvent::DelegationCompleted`。如果这条 replay 路径没有覆盖，未来 session 读取或 trace 展示重构时仍可能破坏兼容性。

## 本次修改

- 新增 `resume_accepts_legacy_delegation_result_without_critic_notes`。
- 测试直接写入旧格式 `DelegationCompleted` JSONL 事件。
- 断言 `resume(...)` 能读取事件，`critic_notes` 默认为空，并且 trace event 描述仍能生成 delegation summary。

## 设计原则

新增诊断字段不能让旧事件日志失效。事件 replay 是 session 的长期兼容边界，应该覆盖“旧 JSONL -> ExecutionEvent -> trace summary/detail”的实际路径，而不只测内部类型。

这次只补测试，不改变 runtime 或 planner 行为。

## 验证

```bash
cargo test -p xagents-session resume_accepts_legacy_delegation_result_without_critic_notes
cargo test -p xagents-session --lib
```
