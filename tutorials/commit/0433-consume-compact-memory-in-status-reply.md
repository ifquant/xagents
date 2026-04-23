# 0433 - Consume Compact Memory In Status Reply

## 背景

Phase 8 关注 compaction boundary 之后的 runtime 恢复能力。

`SessionMemoryPacket` 已经保存了 `tool_findings` 和 `delegation_history`，但这些信息此前主要通过 `memory_packet` JSON 出现在 resumed planner prompt 里。也就是说，模型或 planner 能看到它们，但 runtime 自己没有把这些字段当成结构化行为输入消费。

这不符合当前主线目标：compaction 不应该只是 persistence/schema 能力，而应该影响 resume 后的行为。

## 改动

本提交把 compact memory 接入 `resumed_status_reply_from_memory(...)`。

当用户在 resumed session 中询问 `what next` / `status` / `接下来做什么` 这类状态问题时，runtime 会直接生成 deterministic status answer，并在其中结构化使用：

- `tool_findings.last()` -> `latest_tool_finding`
- 已完成或有摘要的 delegation 记录数量 -> `delegation_results`
- 最新 delegation summary/status -> `latest_delegation_summary`

这条路径不走 planner，也不是从 prompt 文本里重新解析自然语言；它使用已经反序列化的 `SessionMemoryPacket`。

## 边界

本提交不扩 query/group-by/CLI，也不新增 protocol 类型。

原因是 `tool_findings` 和 `delegation_history` 已经是 existing core contract。当前缺口是 runtime 没有结构化消费它们，不是 contract 不足。

## 测试

新增/强化两类 runtime 回归：

- 工具执行后经过 compaction，再 `continue_session(..., "what next")`，status answer 会包含非空 `latest_tool_finding`。
- delegatable model step 产生 delegation memory 后，再 `continue_session(..., "what next")`，status answer 会包含 `delegation_results: 1` 和最新 delegation summary。

这两个测试证明 compact memory 不再只是 prompt 文本，而是 resumed runtime status 行为的输入。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib resumed_status_check_without_active_queue_uses_memory_summary
cargo test -p xagents-runtime --lib delegatable_model_step_emits_worker_delegation_events
cargo test -p xagents-runtime --lib
cargo fmt --check
```
