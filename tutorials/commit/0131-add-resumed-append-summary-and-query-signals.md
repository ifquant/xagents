## 背景

上一轮我们已经把 `Append` 型 resumed confirmation 从普通 `plan` 节点里显式分离出来：

- 事件层会写 `resume_confirmation_source` / `plan_control_kind`
- trace detail 会显示成 `resume-append-plan`

但这还停留在 detail 视图。

如果你想跨 session 回答下面这些问题：

- 最近哪些 trace 命中过 resumed append
- 哪些 trace 不止命中一次 resumed append
- resumed append 主要集中在哪类 session

你还是只能点开 trace detail 一条条看。

## 这次要解决什么

把 `resume-append-plan` 从“detail 节点可见”推进成“summary/query/aggregate 可直接消费”：

1. `PlanningTraceSummary` 直接累计 `resumed_append_count`
2. `PlanningTraceQuery` 允许按这个计数过滤
3. sort 增加 `ResumedAppendPlans`
4. aggregate stats 直接输出：
   - `resumed_append_total`
   - `resumed_append_traces`

这样 resumed append 才算真正进入 trace 的主分析面。

## 改动概览

### `crates/session/src/lib.rs`

- `PlanningTraceSummary` 新增：
  - `resumed_append_count`
- `PlanningTraceQuery` 新增：
  - `resumed_append_min`
  - `resumed_append_max`
- `PlanningTraceSort` 新增：
  - `ResumedAppendPlans`
- `PlanningTraceAggregateStats` 新增：
  - `resumed_append_total`
  - `resumed_append_traces`

summary 在处理 `TaskQueueRecorded` 时，如果发现：

- `queue_update_action == Append`
- 且 `plan_control_kind` 属于 resumed confirmation 路径

就会把 `resumed_append_count += 1`。

### `crates/cli/src/main.rs`

CLI 现在新增：

- `--resumed-append-min`
- `--resumed-append-max`
- `--sort resumed-append-plans`

同时 summary 输出和 aggregate 输出也会带：

- `trace_resumed_appends`
- `stats_resumed_append_total`
- `stats_resumed_append_traces`

### 测试

新增两条测试：

- `session_trace_query_filters_and_sorts_by_resumed_append_count`
- `search_reports_resumed_append_aggregate_stats`

第一条锁住 filter / sort 行为，第二条锁住 cross-session aggregate 统计。

## 为什么这一步值得单独做

因为 trace detail 和 trace summary 是两个不同层次。

detail 解决的是：

- “我点开这条 trace 后，能不能看懂它发生了什么”

summary/query 解决的是：

- “我在几十条甚至几百条 trace 里，能不能先把候选集筛出来”

很多系统只做 detail，不做 summary，结果就是：

- 每条 trace 都能解释
- 但系统层面的模式永远看不出来

这次补的正是这个缺口。

## 补充知识

### 1. 计数字段比布尔字段更稳

这里没有加 `has_resumed_append`，而是加了 `resumed_append_count`。

原因很简单：

- 布尔只能回答“有没有”
- 计数还能回答“命中过几次”

一旦以后 planner/runtime 允许一条 trace 出现多次 resumed append，计数字段不用改协议，布尔字段就会立即不够用。

### 2. aggregate 里最好同时给 total 和 traces

这里只给：

- `resumed_append_total`

还不够。

因为它可能意味着：

- 两条 trace 各 1 次
- 也可能是一条 trace 连续 2 次

所以还要同时保留：

- `resumed_append_traces`

这两个量合起来，才更接近真实分布。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

重点确认：

- summary 会累计 `resumed_append_count`
- query 能按 resumed append 过滤和排序
- aggregate 会输出 resumed append 的总次数和命中 trace 数
- CLI 参数和输出字段都已经接通

## 未覆盖项

- 这次没有给 resumed append 单独增加新的 `group-by`
- 也没有把 resumed append 统计直接回流到 planner/runtime policy
- 当前目标只是先让它成为 summary/query/aggregate 的正式分析信号
