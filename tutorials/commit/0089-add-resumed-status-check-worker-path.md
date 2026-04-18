# 背景

之前 `xagents` 对恢复后的输入主要有两条路：

- 明确 continuation：直接 resume active queue
- 其他 resumed input：重新交给 planner route

这在“继续执行”类请求上没有问题，但对另一类输入不够准确：

- `what next`
- `what should we do next`
- `current state`
- `当前状态`

这些更像是在问“现在到哪了”，而不是“请继续跑下去”。

如果还把它们当成 queue continuation 或 planner reroute：

- 要么会误把 unfinished queue 继续执行掉
- 要么会浪费一轮 planner round 去重路由一个本质上是状态查询的问题

# 主要目标

- 给 resumed input 增加一条显式的 `status-check` worker path
- 让恢复后的进度查询直接利用重建好的 planner prompt
- 避免这类请求误触发 direct resume 或 planner routing

# 改动概览

这次主要改了：

1. `crates/runtime/src/lib.rs`

- 从 `request_prefers_resume_queue(...)` 里移除了 `what next`
- 新增 `request_prefers_resumed_status_check(...)`
- 在 `CoordinatorObservation::ResumedInput` 分支里，优先识别 status-check 请求
- 命中后直接派发一个 resumed worker turn：
  - `resumed_planner_prompt` 继续带上
  - `consumed_planner_round = false`
  - 不走 planner router
  - 不走 queue direct resume

2. 测试

- `resumed_status_check_skips_planner_route_and_uses_context_summary`
  - 验证恢复后的 `what should we do next` 不会误走 planner route
  - 同时能利用 resumed planner prompt 回答
- `what_next_status_check_does_not_resume_unfinished_queue_directly`
  - 验证 `what next` 不会误把 unfinished queue 直接跑下去
  - 也不会变成 `wrong resumed planner route`

3. `README.md`

- 同步说明 resumed `status-check` 的新行为

# 关键知识

## 1. “问状态”不等于“继续执行”

这是 agent runtime 很容易混淆的一点。

对人来说：

- `continue`
- `resume`

是在发执行指令。

但：

- `what next`
- `current state`
- `当前状态`

是在问系统“你现在知道什么”。  
它们应该优先消耗已有上下文，而不是立刻推进工作流。

## 2. resumed planner prompt 不只是给 planner 用

这次一个重要思路是：

- 恢复阶段重建出来的 `planner prompt`

不一定只能给 planner router。  
它也可以直接当作 worker model 的系统上下文，帮助模型回答：

- 当前 active events 是什么
- 现在 unfinished queue 长什么样
- 最近的 final output 是什么

这样就能少走一轮 planner，同时仍然保留恢复时的上下文质量。

# 补充知识

## 1. continuation intent 和 status-check intent 最好分开维护

不要把所有“短句”都塞进一个 helper 里。

这次是两个显式函数：

- `request_prefers_resume_queue(...)`
- `request_prefers_resumed_status_check(...)`

这样后续扩词表时，不会把“继续执行”的触发词和“仅查询状态”的触发词混在一起。

## 2. 恢复语义测试要同时防两种误判

这里的测试不是只证明“走了正确路径”，还要证明“没走错误路径”：

- 没有 `QueueUpdateAction::Resume`
- 没有 `wrong resumed planner route`

否则很容易出现：

- 最终输出看着像是状态回答
- 但中间其实已经白白做了一轮 planner route 或 queue continuation

# 验证

这次执行了：

```bash
cargo test -p xagents-runtime --lib resumed_status_check_skips_planner_route_and_uses_context_summary
cargo test -p xagents-runtime --lib what_next_status_check_does_not_resume_unfinished_queue_directly
cargo fmt
cargo test
```

# 未覆盖项

- 这次还没有把更多模糊 acknowledgement（如 `ok`、`好的`）纳入 status-check 语义
- 这次也没有为 status-check 单独增加 trace/query 维度
- 这次没有改变普通新请求在 resumed 场景下仍然走 planner 的默认行为
