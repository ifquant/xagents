# 背景

`xagents` 现在已经支持：

- queue-aware resume
- `QueueUpdateAction::Resume`
- preplanned control-path continuation
- planner round 的真实消耗统计

但恢复语义里还有一个小噪声：

- 如果 session 里已经有一条来自 low-budget control-path 的 `preplanned` unfinished queue
- 用户恢复时输入的是 `finish it`、`wrap up`、`收尾` 这类低信息量收尾请求

系统之前仍然会先把这句新输入送回 planner。  
这在行为上不够像 Claude Code，因为这类请求本质上不是“我要改任务方向”，而更像“把已经在进行中的恢复链跑完”。

# 主要目标

- 对低预算、preplanned 的恢复链增加一个更贴近 continuation 的 direct-resume 分支
- 只放宽 preplanned control-path queue，不放宽普通 unfinished queue
- 保持 planner budget 语义不被这类恢复请求污染

# 改动概览

这次主要改了：

1. `crates/runtime/src/lib.rs`

- 新增 `request_prefers_preplanned_queue_wrap_up(...)`
- 当满足以下条件时，`continue_session(...)` 会直接从 memory 里的 active queue 恢复：
  - `remaining_planner_rounds <= 1`
  - `active_queue_preplanned == true`
  - 用户输入是低信息量收尾请求，如：
    - `finish it`
    - `wrap up`
    - `wrap it up`
    - `收尾`
    - `收个尾`
    - `做完它`
- 这条恢复路径继续沿用 `QueueUpdateAction::Resume`
- 对应的 `CoordinatorPlanned.reason` 会明确记录 `low_budget_preplanned_wrap_up=true`

2. 测试

- 新增测试：`low_budget_preplanned_wrap_up_request_resumes_queue_directly`
  - 验证 low-budget + preplanned queue 遇到 `finish it` 时会 direct resume
  - 验证不会误走 “wrong resumed planner route”
- 新增测试：`non_preplanned_wrap_up_request_still_uses_planner_route`
  - 验证普通 unfinished queue 仍然保持保守，`finish it` 不会被自动放宽成 direct resume

3. `README.md`

- 同步说明 low-budget preplanned queue 的 wrap-up continuation 语义

# 关键知识

## 1. continuation 不是“所有模糊输入都直接续跑”

这次没有把所有短输入都视为 resume queue。  
条件是三层同时满足：

- queue 还存在
- queue 是 `preplanned`
- planner budget 已经低到值得避免额外重路由

这样才能把“继续完成已经形成的恢复链”和“用户发了一个新模糊请求”区分开。

## 2. `preplanned` provenance 在这里非常关键

如果没有之前做的 `active_queue_preplanned`：

- runtime 只能看到“有 unfinished queue”
- 但不知道它到底是普通任务队列，还是 control-path frontload 形成的恢复链

这次之所以能放心放宽 `finish it`，就是因为 `preplanned` provenance 已经通过：

- event log
- session memory
- resumed continuation

一路保留下来了。

# 补充知识

## 1. 行为放宽最好做成“窄门”

这种输入理解很容易越做越宽，最后误判用户意图。  
更稳的做法是：

- 先只放宽一类来源清晰的 queue
- 再只接受一组低歧义的 wrap-up 词
- 最后用对照测试证明普通 queue 仍然不走这条路

这比一开始把 “ok / 好的 / 行 / yes” 全算 continuation 更可靠。

## 2. 恢复路径测试最好验证“有没有误走错误分支”

这里的测试不是只看最终输出，而是显式断言：

- 有没有 `QueueUpdateAction::Resume`
- 有没有 `consumed_planner_round: false`
- 有没有 `wrong resumed planner route`

恢复逻辑最容易出现“最后结果看着对，但中间其实绕远路”的假阳性。  
所以测试要盯执行分支，而不是只盯最后一句文本。

# 验证

这次执行了：

```bash
cargo test -p xagents-runtime --lib low_budget_preplanned_wrap_up_request_resumes_queue_directly
cargo test -p xagents-runtime --lib non_preplanned_wrap_up_request_still_uses_planner_route
cargo fmt
cargo test
```

# 未覆盖项

- 这次还没有把 wrap-up continuation 继续推广到普通 unfinished queue
- 这次也没有把更多模糊短句（例如 `ok` / `好的`）纳入 direct-resume 范围
- 这次没有新增 query/summary 层对这类 wrap-up continuation 的单独统计
