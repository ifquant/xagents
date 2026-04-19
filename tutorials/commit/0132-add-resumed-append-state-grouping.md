## 背景

上一轮已经把 resumed append 拉进了 summary/query 主路径：

- 有 `resumed_append_count`
- 能按 `--resumed-append-min/max` 过滤
- 能按 `resumed-append-plans` 排序

但这仍然偏“数值视角”。

如果你想回答：

- resumed append 主要是“偶发一次”还是“经常多次”
- 哪条 path / outcome 更容易出现多次 resumed append

只看原始计数还不够直观。

## 这次要解决什么

把 `resumed_append_count` 收口成更适合聚合分析的离散状态：

- `none`
- `single`
- `multiple`

然后把这组状态接进 `group-by` 主路径。

## 改动概览

### `crates/session/src/lib.rs`

新增 `PlanningTraceGroupBy` 维度：

- `ResumedAppendState`
- `PathResumedAppendState`
- `OutcomeResumedAppendState`
- `PathOutcomeResumedAppendState`

聚合时会把 `resumed_append_count` 折算成：

- `0 -> none`
- `1 -> single`
- `>=2 -> multiple`

最终生成的 grouped key 形如：

- `resumed_append_state:none`
- `path:model|resumed_append_state:single`
- `outcome:message_merged|resumed_append_state:multiple`
- `path:model|outcome:message_merged|resumed_append_state:multiple`

### `crates/cli/src/main.rs`

CLI 对应新增了 group-by 枚举：

- `resumed-append-state`
- `path-resumed-append-state`
- `outcome-resumed-append-state`
- `path-outcome-resumed-append-state`

也就是说，这组状态现在不只是 session 内部概念，而是 CLI 的正式查询入口。

### 测试

新增两条测试：

- `search_supports_resumed_append_state_grouping`
- `search_supports_path_outcome_resumed_append_state_grouping`

第一条锁住基础状态分组，第二条锁住三维组合 key 的输出。

## 为什么不用直接按原始计数 group-by

因为原始计数很容易把分组面炸碎。

比如以后某些 trace 出现：

- 3 次
- 4 次
- 5 次

那 aggregate 就会被拉成很多稀疏 key，不利于快速读模式。

这里先收成：

- `none`
- `single`
- `multiple`

是一个更稳的分析层级：

- 先看模式粗分布
- 真要追细节，再回到 `resumed_append_count`

## 补充知识

### 1. “排序字段”和“分组字段”通常不应该完全一样

`resumed_append_count` 适合：

- 排序
- 范围过滤

而 `resumed_append_state` 更适合：

- 聚合
- 比较
- dashboard 风格的横向读数

这两个视角最好并存，而不是强行统一成一种。

### 2. `single` 和 `multiple` 的边界要稳定

这里故意把 `>= 2` 都压到 `multiple`。

原因不是说 2 次和 5 次没有区别，而是：

- 这层聚合先解决“是否重复出现”
- 不是解决“重复了多少次的细粒度分布”

如果后面真的需要更细，可以再加更专门的 bucket 规则，而不是一开始就把分组做得太碎。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

重点确认：

- resumed append state 的 grouped key 生成正确
- CLI group-by 能映射到 session 层枚举
- 新分组不会破坏已有 aggregate / comparison 查询

## 未覆盖项

- 这次没有把 resumed append state 进一步接回 runtime / planner policy
- 也没有新增按 resumed append state 的独立 filter 字段
- 当前目标只是先把 resumed append 的 group-by 面补齐，让它更适合跨 session 看模式
