## 背景

上一轮已经把 delegation 变成了可审计事件：

- `DelegationRequested`
- `DelegationCompleted`
- child `Worker` 的 `AgentSpawned`

但这些信息还主要停留在事件流里。只要发生 compaction 或 resume，planner 看到的 memory 里仍然没有 delegation 历史，这意味着：

- 系统知道“曾经委托过”
- 但恢复阶段的 planner 不知道

## 主要目标

这次提交的目标是把 delegation 进一步推进到 memory 层：

- `SessionMemoryPacket` 保存 delegation history
- compaction 从事件流重建 delegation history
- resumed planner prompt 带上 delegation 摘要

## 改动概览

### 1. `SessionMemoryPacket` 新增 `delegation_history`

在 `crates/core/src/lib.rs` 中，新增了：

- `DelegationMemoryEntry`
- `SessionMemoryPacket.delegation_history`

`DelegationMemoryEntry` 目前包含：

- `task_step_id`
- `goal`
- `expected_output`
- `status`
- `summary`

仍然使用 `serde(default)`，保持旧 compaction 文件兼容。

### 2. compaction 会从 delegation 事件重建 memory

在 `crates/runtime/src/lib.rs` 的 `session_memory_packet()` 中：

- `DelegationRequested` 会创建一条 memory entry
- `DelegationCompleted` 会补齐 `status` 和 `summary`

这样 delegation 历史不再只活在原始 event log 里，也会进入 typed memory。

### 3. resumed planner prompt 带上 delegation 摘要

在 `crates/session/src/lib.rs` 中，`planner_prompt_for()` 现在会额外输出：

```text
delegation_memory: total=...; completed=...
```

这样恢复阶段至少能先给 planner 一条高层 delegation 提示，再把完整 JSON packet 作为下层事实源。

## 关键知识

### 1. 事件可审计，不等于恢复可用

很多系统做到“event log 里有这个事实”就以为够了，但恢复时真正能用的信息，通常要经过 second pass 重建成更稳定的 memory packet。

这次就是一个典型例子：

- `DelegationRequested` / `Completed` 已经能审计
- 但没进 memory 之前，resume 还是像没发生过 delegation 一样

### 2. delegation memory 先做“历史摘要”，比先做“活动子会话恢复”更稳

如果直接上“恢复 child session 生命周期”，复杂度会非常高。

更稳的顺序是：

1. 先保留 delegation 历史
2. 再让 planner 恢复时看得到 delegation 发生过什么
3. 最后才考虑真正恢复 child 级执行状态

这次做的是前两步。

## 补充知识

### 1. `task_step_id` 是 delegation history 的稳定锚点

在 memory 里保存 delegation 时，最好不要只存一段自然语言 summary，而要挂上稳定标识。

这里最自然的锚点就是：

- `task_step_id`

因为 delegation 本来就是由某个 queue step 触发的。

### 2. Resume prompt 最好同时给“摘要”和“结构化包”

这次的做法仍然延续之前的原则：

- 人类可读摘要：`delegation_memory: total=...; completed=...`
- 结构化包：完整 `memory_packet` JSON

这样既方便快速判断，也不丢底层细节。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test -p xagents-core --lib
cargo test
```

关键新增验证在：

- `delegatable_model_step_emits_worker_delegation_events`

这次它不只检查 delegation 事件，还检查 `resume_context()` 里的 `memory_packet.delegation_history`。

## 未覆盖项

这次还没有覆盖：

- delegation history 的跨 session 查询接口
- 活动 child worker 的恢复
- delegation result 回流成更强的 planner observation
- delegation memory 对 compaction summary 文本的定制化摘要
