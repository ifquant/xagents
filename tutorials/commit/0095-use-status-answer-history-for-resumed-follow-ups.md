## 背景

前面几轮已经把 resumed status-check 收口成了：

- `what next` / `当前状态` 这类明确请求会优先直接从 memory 回答
- 事件流里有 `StatusAnswerRecorded`
- query 层也能统计 `status_answer_count`

但 runtime 策略还留着一个不协调点：

- 第一次 `what next` 会走 memory
- 紧接着用户如果再问一句 `then what` / `然后呢`
- 系统却可能把它当成普通 resumed request，再跑 planner 或 model

这会让连续状态追问的成本忽高忽低，不像 Claude Code 风格 continuation 那样稳定。

## 主要目标

- 把 `status_answer_count` 从统计信号推进成 runtime 策略信号
- 让“已经发生过 status answer”的恢复会话，对模糊状态追问更稳地复用 memory path
- 保持第一轮模糊请求仍然保守，不要一上来就过度放宽

## 改动概览

- `crates/core/src/lib.rs`
  - `SessionMemoryPacket` 新增 `status_answer_count`
- `crates/runtime/src/lib.rs`
  - `session_memory_packet(...)` 会从 `StatusAnswerRecorded` 回放累计次数
  - `request_prefers_resumed_status_check(...)` 改成读取 `prior_status_answers`
  - 当 `prior_status_answers > 0` 时，额外接受：
    - `then what`
    - `what now`
    - `now what`
    - `next?`
    - `and then`
    - `anything else`
    - `然后呢`
    - `接着呢`
    - `还有呢`
    - `下一步呢`
  - worker 的 direct memory-status 分支会先解析 planner prompt 里的 `SessionMemoryPacket`，再做这层判定
- `README.md`
  - 同步说明 `status_answer_count` 已进入 resume policy

## 关键知识

### 1. “模糊追问” 不该和 “第一次状态判断” 用同一规则

像 `what next`、`当前状态` 这种词，本来就强烈表达了“我要状态，不是要执行”。

但 `then what`、`然后呢` 这种词很模糊：

- 有时是在追问状态
- 有时是在催继续执行

所以这次没有一刀切地把它们都归进 status-check，而是增加了一个前提：

- 只有 memory 里已经记录过至少一次 `StatusAnswerRecorded`

这等于告诉 runtime：

- 用户已经进入“连续问状态”的模式了

这时再放宽，误判风险会小很多。

### 2. policy 信号最好来自 persisted memory，不要来自瞬时运行态

如果只是 runtime 临时记一个布尔值，跨 resume 后就断了。

这次把 `status_answer_count` 放进 `SessionMemoryPacket` 的意义是：

- compaction 后还能保留
- resumed planner prompt 能看见
- direct memory-status 分支也能看见

这样策略才是可恢复、可回放、可验证的。

## 补充知识

### 保守默认值仍然重要

这次的设计不是“模糊追问一律当状态请求”，而是：

- 第一次 `then what` 仍然保守
- 已经有 status answer 历史，才放宽

这类策略变化最怕“为了省一次 model/planner 调用，误吞真正的执行请求”。  
所以这里宁可晚一点放宽，也不先做大范围猜测。

## 验证

本次实际跑过：

```bash
cargo test -p xagents-runtime --lib ambiguous_status_follow_up_uses_memory_after_prior_status_answer -- --nocapture
cargo test -p xagents-runtime --lib ambiguous_status_follow_up_without_history_still_uses_planner -- --nocapture
cargo test -p xagents-runtime --lib resumed_status_check_skips_planner_route_and_uses_context_summary -- --nocapture
cargo test -p xagents-runtime --lib what_next_status_check_does_not_resume_unfinished_queue_directly -- --nocapture
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有把 `status_answer_count` 继续做成 planner packet 的独立预算信号
- 这次没有新增更复杂的自然语言状态分类器
- 这次没有改 `session` query/aggregate 的主逻辑
