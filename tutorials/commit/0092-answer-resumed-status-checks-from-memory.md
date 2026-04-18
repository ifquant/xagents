## 背景

前面几轮已经把 resumed status-check 收口成了：

- 不走 planner routing
- 不消耗 planner round
- trace 里显式可见
- query 层也能统计

但还留着一个明显的浪费点：

- runtime 仍然会为 `what next` / `当前状态` 这类低信息量问题再调一次 model provider

这在 Claude Code 风格 continuation 里不够理想，因为如果 session memory 已经足够回答“当前还有哪些未完成工作”，再调一次 model 只是在重复读取上下文。

## 主要目标

- 让 resumed status-check 优先直接使用 session memory 回答
- 只有在确实没有可用恢复上下文时，才继续走旧的 model path

## 改动概览

- `crates/runtime/src/lib.rs`
  - 给 `ActiveQueueState` 补了 `unfinished_step_count()`
  - 新增 `resumed_status_reply_from_memory(...)`
  - worker 回合里，如果当前是 resumed status-check，就在真正解析 tool/model 之前优先尝试用 memory 直接生成答复
- `README.md`
  - 同步说明 status-check 不再默认调用 model provider

## 关键知识

### 1. 恢复态问题分两类

恢复后的自然语言输入并不都一样：

- `continue` / `继续`
  - 更像执行控制
  - 可能需要直接恢复 unfinished queue
- `what next` / `当前状态`
  - 更像读状态
  - 如果 memory 足够，就不该再走一次 model

这次就是把“读状态”这支进一步做轻。

### 2. runtime 内存态不可靠时，可以退回到 prompt 内的 typed memory

一个容易忽视的点是：

- resumed worker turn 发生时，runtime 里的 `active_queue` 不一定已经恢复成运行态对象

但 resumed planner prompt 里其实已经有：

- `memory_packet: { ... }`

所以这次的实现不是只依赖 `active_queue`，而是优先读取：

- runtime 里的 `ActiveQueueState`
- 读不到时，再解析 resumed planner prompt 里的 `SessionMemoryPacket`

这样 direct answer 才不会被实现细节卡住。

## 补充知识

### “不调用 model” 不是“失去上下文”

这里不是简单粗暴地绕开 model，而是把已经结构化好的上下文再利用起来。

如果上下文都已经在 `SessionMemoryPacket` 里：

- `active_queue_goal`
- unfinished steps
- `active_queue_trace_id`
- 上次 summary / final output

那直接答复反而更稳，因为不会引入额外生成噪声。

## 验证

本次实际跑过：

```bash
cargo test -p xagents-runtime --lib resumed_status_check_skips_planner_route_and_uses_context_summary -- --nocapture
cargo test -p xagents-runtime --lib what_next_status_check_does_not_resume_unfinished_queue_directly -- --nocapture
cargo test -p xagents-runtime --lib resumed_status_check_without_active_queue_uses_memory_summary -- --nocapture
cargo test -p xagents-runtime --lib resumed_natural_language_turn_consumes_context_summary -- --nocapture
```

提交前还会补跑：

```bash
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有把 memory-based status answer 再做成单独事件类型
- 这次没有加入更复杂的自然语言分类，例如区分“求建议”和“求当前状态”
- 这次没有改 `brains`、`session`、`cli` 的主逻辑

