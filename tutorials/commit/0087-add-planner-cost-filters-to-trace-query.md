# 背景

上一轮我们已经把 `consumed_planner_round` 从 `ExecutionEvent::PlannerDecisionRecorded` 推到了 `PlanningTraceSummary` 和跨 session aggregate。

但那还只解决了“看得见总量”，没有解决“查得出来”。如果想区分下面两类 trace，CLI 还得靠人眼手工翻：

- direct resume / model follow-up 这种没有真实消耗 planner round 的 continuation
- failure / timeout / delegation recovery 这种真的多次进入 planner 的高成本 trace

所以这一轮的目标不是继续改 runtime，而是把已经存在的 planner-cost 指标接进 query API。

# 主要目标

- 给 `PlanningTraceQuery` 增加 planner-cost 过滤条件
- 给 trace query 增加按 planner 消耗排序的能力
- 把这组能力暴露到 `xagents trace` 和 `xagents trace-search`

# 改动概览

这次主要改了四个地方：

1. `crates/session/src/lib.rs`

- `PlanningTraceQuery` 新增：
  - `planner_rounds_consumed_min`
  - `planner_rounds_consumed_max`
- `PlanningTraceSort` 新增：
  - `PlannerRoundsConsumed`
- `trace_matches_query(...)` 开始按 planner 消耗做过滤
- 单 session / 跨 session 的排序逻辑都支持按 `planner_rounds_consumed` 降序排列
- 新增测试，验证：
  - 可以筛出 planner 消耗在指定区间内的 traces
  - 新排序会把更高 planner 成本的 trace 放前面

2. `crates/cli/src/main.rs`

- `trace` 和 `trace-search` 新增：
  - `--planner-rounds-consumed-min`
  - `--planner-rounds-consumed-max`
- `--sort` 现在支持 `planner-rounds-consumed`

3. `README.md`

- 补充说明 trace CLI 已经支持按 planner 成本筛选和排序

4. `tutorials/commit/0087-add-planner-cost-filters-to-trace-query.md`

- 记录这次为什么做、怎么做、验证了什么

# 关键知识

## 1. “记录指标”不等于“指标可用”

很多系统在可观测性上会卡在半路：

- 事件里已经有字段
- summary 里也有累计值
- 但 query API 没有 filter / sort

结果就是“理论上可分析，实际上不好用”。  
这一轮补的正是最后一公里：让 `planner_rounds_consumed` 从统计字段变成查询条件。

## 2. 过滤条件最好做成区间，不要只做布尔开关

如果这里只加一个 `has_planner_rounds_consumed: bool`，只能回答：

- 有没有消耗过 planner

但很多实际问题要问的是：

- 哪些 trace 完全没花 planner round
- 哪些 trace 至少花了 2 轮
- 哪些 trace 落在 1 到 3 轮之间

所以这里直接做 `min/max`，布尔语义也能表达：

- `min=1` 等价于“至少消耗过一次”
- `max=0` 等价于“完全没消耗 planner round”

# 补充知识

## 1. CLI 枚举参数会自动把驼峰枚举名转成长横线

这里 Rust 枚举里新增的是：

```rust
PlannerRoundsConsumed
```

但在 `clap` CLI 里，对应值会变成：

```bash
--sort planner-rounds-consumed
```

这是 `ValueEnum` 的默认行为。写 CLI 文档时要按命令行看到的名字写，不要直接抄 Rust 枚举名。

## 2. 排序 tie-break 要稳定

当多个 trace 的 `planner_rounds_consumed` 一样时，如果没有稳定 tie-break，列表顺序会来回抖。

这次排序后面继续接了：

- `last_updated_at_ns`
- `session_id`
- `trace_id`

这样输出在 replay、测试和人工比较时都更稳定。

# 验证

这次执行了：

```bash
cargo test -p xagents-session --lib session_trace_query_filters_and_sorts_by_planner_rounds_consumed
cargo test -p xagents-session --lib file_session_store_can_search_across_sessions
cargo test -p xagents-session --lib aggregate_stats_support_time_buckets_and_top_n
cargo fmt
cargo test
```

# 未覆盖项

- 这次还没有新增按 planner 成本的 grouped aggregate 维度
- 这次还没有让 runtime policy 直接消费 query 侧的 planner-cost 结果
- 这次也没有新增 `resume_count` 和 planner-cost 的组合过滤语法
