## 背景

上一轮已经把 `plan_control_kind_history` 接进了：

- `SessionMemoryPacket`
- `PlannerObservation::ResumedInput`
- `PlannerContextPacket`
- built-in planner 的弱 resumed confirmation fallback

但 runtime 自己的 direct-resume 判定还留着一个不对称点：

- planner 看得懂这段 typed control history
- runtime 在恢复 unfinished queue 时，却还是主要依赖 `resume_confirmation_source_history`

这会导致一个 awkward 状态：同一段恢复上下文里，planner 已经能根据 typed history 理解“这是确认继续”，runtime 却可能还要把它当成信息不足的新请求。

## 主要目标

把 `plan_control_kind_history` 继续推进到 runtime 的 resumed confirmation policy：

1. direct resume 判定也能读取 typed control history
2. `ResumedHistoryConfirmationFollowUp` 和 `ResumedLowBudgetConfirmationFollowUp` 不再只影响 planner fallback
3. runtime / planner 对同一段 resumed confirmation history 保持一致语义

## 改动概览

- 在 `crates/runtime/src/lib.rs` 中：
  - direct-resume 的 resumed confirmation 判定现在会把 `plan_control_kind_history` 当成 source history 的 fallback
  - `ResumedHistoryConfirmationFollowUp` 会被当成 history-based confirmation 历史
  - `ResumedLowBudgetConfirmationFollowUp` 和 `ResumedResumeConfirmationFollowUp` 会被当成 low-budget confirmation 历史
  - 这样即使 `resume_confirmation_source_history` 为空，runtime 仍然能从 typed control history 推出“这句 `ok` 其实是在确认继续”
- 补了两条 runtime 测试：
  - 只靠 `ResumedHistoryConfirmationFollowUp` history，也能 direct resume 并落 `HistoryBasedStatusFollowUpConfirmation`
  - 只靠 low-budget confirmation 相关的 control history，也会沿当前 runtime 语义进入 history-based resumed confirmation 分支
- 在 `README.md` 中：
  - 同步说明 runtime 也开始直接消费 `plan_control_kind_history`

## 关键知识

### 1. fallback 要前后一致，否则协议会分叉

如果 planner 和 runtime 对同一份 history 用不同规则，系统就会出现一种很难追的分叉：

- planner 说“这是一条已经建立的 resumed confirmation 链”
- runtime 说“我还没看到足够证据，先别 resume”

这种不一致比“都保守”更糟，因为 trace 上看起来上下游都没报错，但行为会莫名抖动。

这次提交的核心不是增加新 heuristic，而是消除这条上下游分叉。

### 2. typed control history 比字符串 provenance 更适合做补偿信号

`resume_confirmation_source_history` 本身已经比 reason 文本强很多，但它仍然是“恢复确认来源”的解释结果。

`plan_control_kind_history` 更底层，它记录的是：

- 这个 session 里到底命中过哪些 typed control path

所以当 source history 不完整时，control history 非常适合拿来做 fallback，因为它更接近真实控制流，而不是二次归类后的标签。

## 补充知识

### 1. runtime 当前语义里，low-budget confirmation history 仍然会抬升成 history-based direct resume

这次新增的 low-budget fallback 测试看起来可能有点反直觉：为什么 low-budget control history 最后断言的是 `HistoryBasedStatusFollowUpConfirmation`？

原因不是测试写错，而是 runtime 现有语义就是这样：

- 只要确认链历史已经存在
- 即使它最初来自 low-budget 分支
- 后续弱确认词也会优先沿“已建立的历史链”继续走 history-based direct resume

所以这次测试锁住的是“runtime 现有策略在 control history fallback 下保持一致”，而不是重新改写这条策略。

### 2. 同一条 typed signal 同时服务 planner 和 runtime，才算真正进入主路径

很多字段一开始都会经历两个阶段：

1. 先进入 trace/query，方便人看
2. 再进入 runtime/planner，真正影响行为

`plan_control_kind_history` 这一轮算是从“planner 已消费、runtime 还没消费”推进到了“恢复主路径两边都消费”的状态。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test
```

重点验证：

- runtime direct-resume 对 `plan_control_kind_history` 的 fallback
- history-based 和 low-budget confirmation history 在 runtime 侧的恢复行为
- 现有 resumed confirmation 测试没有被这次 fallback 收口破坏

## 未覆盖项

- 这次还没有改变 runtime 对 low-budget confirmation history 的总体晋升策略，只是让 control history fallback 与现有策略对齐
- 也没有把 `plan_control_kind_history` 继续推进到更广的 frontload / stop / replan budget policy
- 当前重点是先确保 resumed confirmation 这条主路径上，planner 和 runtime 对 typed control history 的解释不再分叉
