# 0053: 把 planner 升级成 queue-aware，并让 compaction 产出 typed memory

这一步是 `xagents` 对齐 Claude Code 主线的一次真正结构升级。

对应提交主题可以概括成：

- planner 不再只返回单步 `PlanDecision`
- runtime/session 不再只靠自由文本 summary 维持恢复

## 背景

之前的主链虽然已经有：

- `observe -> plan -> execute -> merge`
- success / failure / review / timeout 的 follow-up
- typed observation 和 planning trace

但它仍然有两个明显短板：

1. planner 只会告诉 runtime “下一步做什么”
2. compaction 只会留下一个自由文本 summary

这两个点都会让系统在长任务和恢复场景里变脆。

如果只知道“下一步是什么”，你很难稳定表达：

- 当前总目标是什么
- 已完成了什么
- 还剩下什么
- 为什么这一轮要重规划

如果 compaction 只有一句字符串 summary，planner 在 resume 后就只能重新猜。

## 这次主要改了什么

### 1. planner 输出升级成 `PlanningArtifact`

现在 planner 输出不再只是：

```rust
PlanDecision
```

而是：

```rust
PlanningArtifact {
    goal,
    queue,
    decision,
    done_condition,
    replan_reason,
}
```

这里最重要的不是字段变多，而是 runtime 终于开始把“计划”当成一个真正对象来看待。

`queue` 本身是线性的 `TaskQueue`，里面是若干 `TaskStep`：

- `TaskStepId`
- `TaskStepKind`
- `TaskStepStatus`
- `instruction`
- `delegatable`

当前仍然只支持线性 queue，不支持 DAG，也不支持并发 step。

这是刻意收紧，不是能力不足。

因为当前最重要的是先把：

- 计划对象
- step 状态
- replan 原因

稳定落到协议和事件流里。

### 2. event log 现在能看见 queue 和 step

这次新增了这些关键事件：

- `TaskQueueRecorded`
- `TaskStepStarted`
- `TaskStepCompleted`
- `TaskStepFailed`

同时，原有这些事件也加上了 `task_step_id`：

- `CoordinatorObservationRecorded`
- `CoordinatorPlanned`
- `ToolCall*`
- `MessageMerged`

这件事的意义非常直接：

以前 trace 里只能看见“规划过了、执行过了”，但很难稳定回答“这是哪一个 step”。

现在至少协议上已经能回答：

- 这条 planner decision 对应哪个 queue
- 这个工具调用属于哪个 step
- 这个 merge 是哪个 step 产出的结果

### 3. compaction 产物升级成 typed memory

这次没有推翻旧的 `summary` 字符串，而是在其上加了：

```rust
SessionMemoryPacket
```

里面最关键的字段包括：

- `session_goal`
- `completed_steps`
- `open_steps`
- `important_outputs`
- `tool_findings`
- `critic_findings`
- `pending_questions`
- `last_user_intent`

并且 compaction 现在会产出：

```rust
CompactionArtifactV2 {
    memory_packet,
    active_events_from_seq,
    source_event_count,
}
```

实际落盘仍然沿用原来的 `SessionCompaction` 文件格式，但已经携带 `memory_packet`，所以旧 session 还能读，新 session 也有 typed memory。

### 4. `resume_context` 不再只靠 summary 字符串

现在 `resume_context()` 会返回：

- `summary`
- `memory_packet`
- `active_events`
- `turns_completed`
- `final_output`

然后 `PlannerContextPacket` 也开始带 `memory_packet`。

这意味着 resumed planner 至少可以拿到一个稳定结构，而不是只能看一段拼出来的文本提示。

## 这次为什么没有把 delegation 做得很深

计划里提到了 `DelegationRequest` / `DelegationResult`，这次也已经把类型放进稳定边界里了。

但行为层只做了最小挂钩，没有直接做多层 child runtime。

原因很简单：

- queue 和 typed memory 才是更基础的骨架
- 如果先做深 delegation，后面 queue / memory 再改，返工会更大

所以这一步的 delegation 重点是：

- 先把 contract 立住
- 先让 critic review 路径可以挂上 delegation 语义

而不是立刻做“多 agent swarm”

## trace 视图为什么也要跟着升级

如果只升级 planner 协议，不升级 replay/trace，结果就是：

- 机器知道已经有 queue / step
- 人看到的 trace 还是老样子

所以这一步也把 trace node 继续向前推了一点，增加了：

- `step-start`
- `step-complete`

于是 detail 视图现在更接近：

`observe -> plan -> step-start -> execute -> step-complete -> merge`

这比单纯堆原始 JSON 更像真正的 agent runtime 心智模型。

## 两个补充知识

### 1. “强类型 memory”最大的价值不是更优雅，而是可恢复

很多系统会把 long-session 处理做成一句摘要字符串，短期看很方便。

但一旦系统需要：

- resume
- replan
- compare old/new state
- 做 GUI / remote protocol

字符串就会很快变成障碍。

所以 memory packet 真正的价值是：

- 让恢复语义变成可组合对象

而不只是“写得更像文档”。

### 2. step id 要尽量尽早进入事件协议

当系统开始有 queue 之后，最容易犯的错是：

- queue 在内存里有
- event 里没有 step identity

结果是回放时又得重新猜“这个 tool call 属于哪个 step”。

这次给 `ToolCall*`、`MessageMerged` 等事件加 `task_step_id`，本质上就是在避免这个坑。

## 验证

这次验证命令：

```bash
cargo check
cargo test
```

全部通过。

## 未覆盖项

这一步故意没做：

- 真正的多层 delegation runtime
- DAG task graph
- 并发 step 执行
- 真实模型驱动的 memory summarization
- 完整 Claude Code 风格 CLI / TUI

这一步只解决更基础的问题：

- planner 产物有 queue 了
- session compaction 有 typed memory 了
- event/trace 至少认得 step 了
