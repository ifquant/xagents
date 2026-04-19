# 背景

前面几轮已经把 resumed continuation 的来源拆成了显式 `ResumeProvenance`，也能在 trace 和 aggregate query 里看到：

- 这是用户显式 `continue/resume`
- 这是 low-budget preplanned wrap-up
- 这是看完状态答复之后的确认继续

但这些信息之前主要停留在“事件可看见、查询可筛选”的层面。runtime 在做恢复态判断时，真正能直接依赖的只有 `status_answer_count`，还不知道“这种 resume heuristic 以前到底命中过没有”。

这会带来一个小但真实的问题：

- 第一次看到 `go ahead` / `那就继续` 这类确认词，可以用已有规则走 direct resume
- 但如果用户接着只回一个更弱的确认词，比如 `ok` / `好的`
- 系统之前并不知道这是“延续刚才那条恢复确认链”，所以容易重新掉回 planner 路径

这一步就是把 `resume_provenance` 从查询信号继续推进成恢复策略信号。

# 主要目标

这次提交做三件事：

1. 让 `SessionMemoryPacket` 记录 `resume_provenance_history`
2. 让 `PlannerObservation::ResumedInput` 和 `PlannerContextPacket` 也显式带这组历史
3. 让 runtime / built-in planner 在恢复态下利用这组历史，识别“已经发生过一次 status-follow-up confirmation 之后的弱确认词”

# 改动概览

涉及文件：

- `/Users/dev/workspace2/agents_research/xagents/crates/core/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/crates/brains/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/README.md`

核心新增类型：

- `ResumeProvenanceHistoryEntry`

核心协议变化：

- `SessionMemoryPacket.resume_provenance_history`
- `PlannerObservation::ResumedInput.resume_provenance_history`
- `PlannerContextPacket.resume_provenance_history`

runtime 侧变化：

- `session_memory_packet(...)` 现在会在回放 `TaskQueueRecorded { queue_update_action: Resume, resume_provenance: ... }` 时累计 provenance 次数
- `continue_session(...)` 在恢复态会把这组历史带进 `CoordinatorObservation::ResumedInput`
- `request_prefers_status_answer_resume_confirmation(...)` 现在除了看 `prior_status_answers`，还会看是否出现过 `LowBudgetStatusFollowUpConfirmation`
- 因此像 `ok` / `okay` / `sounds good` / `好的` / `行` 这类弱确认词，只有在“之前已经命中过一次 status-follow-up confirmation”时，才会被放宽解释

planner 侧变化：

- built-in planner 现在也能从 resumed observation / planner packet 直接读取这组历史
- 对于带有 `LowBudgetStatusFollowUpConfirmation` 历史的弱确认词，会返回显式 `resumed-resume-confirmation-follow-up` 语义，而不是把它当成普通新请求

# 关键知识

## 1. “上一次是什么 provenance”不够，很多时候要记“历史命中过几次”

`active_queue_resume_provenance` 只能回答：

- 当前 active queue 最近一次是怎么恢复出来的

但它回答不了：

- 这个 session 以前是否已经多次通过某种 heuristic 恢复过

恢复策略一旦开始依赖“用户是不是在延续刚才那种确认节奏”，单个 last value 就不够了，必须保留 history。

## 2. 把 signal 提升到 packet / observation 层，比让 planner 自己翻 memory 更稳

如果只把历史放在 `SessionMemoryPacket` 里，planner 或 replay 逻辑每次都还要再自己解一层：

- 先确认当前 observation 是 resumed
- 再去看 packet 里有没有 memory
- 再从 memory 找 provenance history

现在直接把它挂到：

- `PlannerObservation::ResumedInput`
- `PlannerContextPacket`

就能让 planner、trace、后面的 provider contract 都拿到同一份显式输入，而不是每层都重新猜一次。

# 补充知识

## 补充 1：这种“把行为 signal 提升成协议字段”的改法，比只写启发式 if/else 更抗漂移

如果只在 runtime 某个 helper 里多加一个 `if prior_hit`，短期也能工作，但后面很容易出现：

- planner 不知道这条信号
- trace/replay 看不出这条信号
- provider 侧也拿不到这条信号

一旦某个恢复策略值得保留，最好尽快把它变成 typed packet / observation 的一部分。

## 补充 2：弱确认词必须绑定上下文历史，否则误判会很重

像 `ok`、`好的`、`行` 这种词本身信息量极低。

如果没有历史门槛就直接解释成 “resume unfinished queue”，误判概率会很高。  
这次的做法是：

- 先要求 `prior_status_answers > 0`
- 再要求 `resume_provenance_history` 里已经出现过 `LowBudgetStatusFollowUpConfirmation`

这样弱确认词只有在明确的恢复链上下文里才会生效。

# 验证

本次使用了这些验证：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-brains --lib planner_route_uses_resume_provenance_history_for_weak_resumed_confirmation -- --nocapture
cargo test -p xagents-runtime --lib low_budget_status_follow_up_confirmation_resumes_queue_directly -- --nocapture
cargo test -p xagents-runtime --lib weak_status_confirmation_requires_resume_provenance_history -- --nocapture
cargo fmt
cargo test
```

# 未覆盖项

这次还没有做这些事：

- 还没有把 `resume_provenance_history` 继续推进到 cross-session aggregate policy
- 还没有给不同 provenance history 设计更细的 planner budget 策略
- 还没有把弱确认词的语义拆成更正式的 continuation outcome 类型
