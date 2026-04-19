## 背景

上一轮我们已经把 resumed append 收成了离散状态：

- `none`
- `single`
- `multiple`

也已经能拿它做 group-by。

但还有一个残留问题：

- 这些状态只存在于 `grouped_counts`
- aggregate/comparison 里还没有一条正式的“状态分布”主统计链

结果就是：

- 你可以自己从 grouped key 里读出分布
- 但不能像 `resume_provenance_counts` 那样直接拿到一套稳定的 counts / deltas

## 这次要解决什么

把 `resumed_append_state` 从“仅存在于 grouped key 的分析视角”推进成 aggregate/comparison 的正式统计维度。

也就是说，除了 `grouped_counts` 之外，还会单独维护：

- `resumed_append_state_counts`
- `resumed_append_state_deltas`

## 改动概览

### `crates/session/src/lib.rs`

`PlanningTraceAggregateStats` 新增：

- `resumed_append_state_counts`

`PlanningTraceAggregateComparison` 新增：

- `resumed_append_state_deltas`

聚合时会复用已有的 `resumed_append_state_key(...)`：

- `0 -> none`
- `1 -> single`
- `>=2 -> multiple`

然后像处理 `resume_provenance_counts` 一样，把它们单独统计出来。

比较窗口开启时，会对 current / baseline 做同样的 diff：

- `current - baseline`

### `crates/cli/src/main.rs`

CLI 现在会直接打印：

- `stats_resumed_append_state_none`
- `stats_resumed_append_state_single`
- `stats_resumed_append_state_multiple`

以及 comparison 对应的：

- `baseline_stats_resumed_append_state_*`
- `delta_resumed_append_state_*`

这样 resumed append state 不再只是 grouped query 的副产品，而是跟其他 aggregate 维度一样的一等输出。

### 测试

这次没有额外再加一个新的专用 compare 测试函数，而是：

1. 扩展已有 `search_reports_resumed_append_aggregate_stats`
2. 扩展已有 `search_supports_compare_window_deltas`

这样可以直接锁住：

- aggregate 总量/状态分布
- compare-window baseline / delta 语义

## 为什么这一步值得单独做

因为 `grouped_counts` 和 “正式 aggregate 统计”是两种东西。

`grouped_counts` 更适合：

- 自由组合
- 临时分析
- ad-hoc 查询

正式 aggregate 统计更适合：

- 稳定输出
- 直接比较
- 被后续自动化或 policy 读取

如果一个维度已经被认为重要到要做长期观察，就不应该只躲在 grouped key 里。

## 补充知识

### 1. grouped key 适合探索，正式 count 适合长期接口

像：

- `path:model|outcome:message_merged|resumed_append_state:single`

这种 key 很强，但它适合探索性查询。

如果你想做更稳定的消费接口，最好再把核心单维统计单独拉出来，否则下游就得一直解析字符串 key。

### 2. delta 为 0 也是有意义的结果

这次顺手修正了一个很容易犯的误判：

- baseline 里是 `none`
- current 里也是 `none`

那 delta 应该是 `0`，不是 `-1`

这类比较逻辑里，“没变化”本身就是有效信息，不能因为我们新增了一个统计维度，就强行期待它出现非零 delta。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

重点确认：

- `resumed_append_state_counts` 会稳定输出
- compare-window 会正确给出 `resumed_append_state_deltas`
- CLI 能打印 current / baseline / delta 三套状态统计

## 未覆盖项

- 这次没有把 resumed append state 继续接回 planner/runtime policy
- 也没有单独新增更多按 resumed append state 的 filter 字段
- 当前目标只是先把它从 grouped key 提升成 aggregate/comparison 的正式统计口径
