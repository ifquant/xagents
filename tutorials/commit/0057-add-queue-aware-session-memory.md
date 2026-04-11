## 背景

前面的几轮已经把 planner / runtime 变成了 queue-aware：

- planner 输出 `PlanningArtifact`
- runtime 维护 `ActiveQueueState`
- trace 会记录 `queue_update_action`

但 resume / compaction 这一层还比较弱。`SessionMemoryPacket` 之前主要只有：

- `completed_steps`
- `open_steps`
- 若干输出摘要

这对“任务做过什么”有帮助，但对“队列最后是怎么被更新的、最后那条队列长什么样”帮助不够。

## 主要目标

这次提交要把 `SessionMemoryPacket` 升级成更像 Claude Code 风格的 queue-aware memory：

- 不只记录 `open_steps`
- 还记录最近的 queue snapshot
- 还记录最近一次 queue update action
- resumed planner prompt 直接带上这层 queue-aware memory 摘要

## 改动概览

这次主要改动有三部分：

1. `crates/core/src/lib.rs`

给 `SessionMemoryPacket` 增加了这些字段，并且都带 `serde(default)`：

- `active_queue`
- `active_queue_goal`
- `active_queue_done_condition`
- `last_queue_update_action`

`serde(default)` 的作用很关键：旧 compaction 文件没有这些字段时，仍然可以正常反序列化。

2. `crates/runtime/src/lib.rs`

`session_memory_packet()` 现在不再只扫 `open_steps`，而是会按事件流重建最近的 queue 状态：

- `TaskQueueRecorded + Replace`：替换当前 queue snapshot
- `TaskQueueRecorded + Append`：把新步骤接到旧 queue 后面
- `TaskQueueRecorded + Stop`：清空 queue
- `TaskStepStarted / Completed / Failed`：更新 step 状态

最后把这个 queue snapshot 一并写进 `SessionMemoryPacket`。

3. `crates/session/src/lib.rs`

`ResumedContext::planner_prompt_for()` 现在会额外输出一行：

```text
active_queue_memory: action=Some(Replace); goal=...; steps=...
```

这样 resumed planner 在看到完整 JSON packet 之前，就已经先拿到一条高层 queue 提示。

## 关键知识

### 1. `open_steps` 和 `active_queue` 不是一回事

`open_steps` 是压缩后的文本列表，适合快速告诉 planner “还有哪些事没做”。

`active_queue` 则是结构化快照，能保留：

- step id
- kind
- instruction
- status
- delegatable

也就是说：

- `open_steps` 更像摘要
- `active_queue` 更像状态快照

两者都保留更稳。

### 2. 向后兼容的 typed memory，关键在 `serde(default)`

一旦持久化结构上线，后面再扩字段就不能假设所有旧文件都带这些字段。

在 Rust + `serde` 里，一个很实用的策略就是：

- 对新增字段加 `#[serde(default)]`
- 把新字段设计成 `Option<T>` 或空集合可落地的类型

这样旧文件就不会因为少字段直接炸掉。

## 补充知识

### 1. Resume 真的有用，往往靠“状态快照”而不是“总结文案”

很多系统以为把一段 summary 文本塞给模型就够了，但真正想恢复任务推进，通常还需要：

- 最近的计划状态
- 哪些步骤完成了
- 哪些步骤失败了
- 计划是被 replace 过还是 append 过

这些都更像状态机信息，而不只是 prose summary。

### 2. 事件回放和 memory 构建最好共用同一套事实源

这次 `SessionMemoryPacket` 的 queue-aware 字段不是凭空生成的，而是从同一批执行事件回放出来的：

- `TaskQueueRecorded`
- `TaskStepStarted`
- `TaskStepCompleted`
- `TaskStepFailed`

这样 trace、resume、审计看到的事实才更一致。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test
```

新增关键测试：

- `resume_context_carries_queue_aware_memory_packet`

它验证 compaction 之后的 resumed context 里，确实能拿到：

- `last_queue_update_action`
- `active_queue`
- queue-aware resumed planner prompt

## 未覆盖项

这次还没有覆盖：

- 在 resume 时直接恢复 active queue 执行，而不是只把它提供给 planner
- queue-aware memory 的跨 session 查询接口
- compaction 对 queue 版本演进的更细粒度保留策略
- delegation state 进入 `SessionMemoryPacket`
