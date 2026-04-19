## 背景

前面几轮已经把恢复态确认链拆成了几层可见信号：

- `resume_provenance_history`
- `resume_confirmation_source_history`
- `plan_control_kind_history`

这些信息已经足够让 query 和 trace 看清楚发生过什么，但在真正的 runtime / planner 行为层里还留着一个粗糙点：

- 只要 `HistoryBased` 和 `LowBudget` 两类历史都出现过，恢复确认分流就容易退化成“谁出现过就先算谁”

这会导致混合历史下的弱确认词判断不够稳定。

## 主要目标

这次要把“恢复确认主模式”提升成正式协议，并让 runtime / planner 真正消费它：

1. 新增顶层 typed 字段 `dominant_resume_confirmation_pattern`
2. 让 session memory 回放时主动重建这条模式
3. 让 runtime / planner 在混合历史下按 dominant pattern 分流，而不是继续扫描一堆计数临时猜

## 改动概览

- 在 `crates/core/src/lib.rs` 中：
  - 新增 `ResumeConfirmationPattern`
  - 把 `dominant_resume_confirmation_pattern` 接进：
    - `SessionMemoryPacket`
    - `PlannerObservation::ResumedInput`
    - `PlannerContextPacket`
- 在 `crates/runtime/src/lib.rs` 中：
  - `session_memory_packet(...)` 现在会根据：
    - `resume_confirmation_source_history`
    - `plan_control_kind_history`
    - 当前 active queue / 最近 planner source
    重建 `dominant_resume_confirmation_pattern`
  - resumed direct-resume policy 现在优先按这条 dominant pattern 分流
  - 混合历史下不再默认把弱确认词优先解释成 history-based
- 在 `crates/brains/src/lib.rs` 中：
  - built-in planner 会优先读取 `dominant_resume_confirmation_pattern`
  - low-budget frontload 在混合历史下也会按 dominant pattern 决定走：
    - `HistoryBased -> Stop`
    - `LowBudget -> Replace`
- 在 `README.md` 中：
  - 同步补充 dominant pattern 的协议和行为语义

## 关键知识

### 1. “历史可见”不等于“行为稳定”

把几组 history 记下来，只解决了：

- 事后能不能解释发生了什么

但没有自动解决：

- 下一次弱确认词到底应该按哪条历史解释

真正让行为稳定的，是把“当前应优先沿用哪条确认链”提升成顶层 typed hint。

### 2. dominant pattern 不是简单的新统计字段

这里新增它，不是为了再做一层报表，而是为了减少行为层里的重复推断：

- runtime 不必再自己扫 source history
- planner 不必再自己扫 control history
- 两边看到的是同一个顶层判断结果

这类字段的价值，在于把“分析结论”推进成“执行输入”。

## 补充知识

### 1. mixed history 是最容易藏 bug 的地方

如果 session 里只出现过一种确认链，系统通常都能工作。

真正容易出问题的是：

- 两种链都出现过
- 但当前又来了一个很短、很弱的信息量确认词，比如 `ok`

这时如果没有 dominant pattern，逻辑就容易退回“谁先被 if 命中算谁”。

### 2. 顶层 typed hint 能减少 runtime/planner 分叉

同一份 session history，如果 runtime 和 planner 各自扫描数组，很容易出现：

- runtime 觉得这是 low-budget
- planner 觉得这是 history-based

把 dominant pattern 放进协议后，这类分叉更容易被压平。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-core --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test
```

重点验证：

- 新协议字段的编解码和构造
- mixed history 下 dominant pattern 对 planner frontload 的影响
- mixed history 下 dominant pattern 对 runtime direct-resume 的影响

## 未覆盖项

- 这次还没有把 `dominant_resume_confirmation_pattern` 再推进到 session query / aggregate 维度
- 也还没有把它扩成更宽的 generic control-history dominance，而是先只收口 resumed confirmation 这条主线
- 当前重点是先把 mixed resumed confirmation history 的行为语义稳定下来
