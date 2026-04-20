# 0151: 给 stop-aware outcome 补正式 aggregate stats

这一提交继续沿 resumed confirmation / stop-pattern 主线往前推，但仍然不扩新的 query 维度。目标很窄：

- `history-based-clean-stop`
- `repeated-continuation-preserving-stop`

这两类已经进入 trace outcome 的 typed label，继续收口成 aggregate / comparison / CLI 的正式统计口径。

## 为什么还要补这一层

上一轮已经做到：

- trace node 会显示 `stop_outcome=...`
- `PlanningTraceSummary.outcome` 会直接落成 stop-aware typed outcome

但如果只停在这里，跨 session 看 clean-stop 和 repeated-stop 的分布时，仍然要去通用的 `outcome_counts` 里自己筛字符串。

这不够像一等信号。

## 这次改了什么

### 1. aggregate stats 新增 `stop_aware_outcome_counts`

`crates/session/src/lib.rs` 现在会从现有的 `trace.outcome` 里只抽两类 stop-aware outcome：

- `history-based-clean-stop`
- `repeated-continuation-preserving-stop`

然后单独累计进：

- `stats.stop_aware_outcome_counts`

这里没有新增新的 summary 字段，也没有新增新的 query filter。

意思很明确：这轮只是把已有 typed outcome 提升成正式统计口径，而不是再造一层协议。

### 2. comparison 也补齐 delta

如果 `trace-search` 走 comparison window，现在也会直接得到：

- `baseline_stats.stop_aware_outcome_counts`
- `stop_aware_outcome_deltas`

这样 clean-stop 和 repeated-stop 的变化可以直接看，不必再自己比两组 `outcome_counts`。

### 3. CLI 直接打印 dedicated stats

`crates/cli/src/main.rs` 现在会输出：

```text
stats_stop_aware_outcome_history-based-clean-stop=...
stats_stop_aware_outcome_repeated-continuation-preserving-stop=...
baseline_stats_stop_aware_outcome_...
delta_stop_aware_outcome_...
```

另外，当单条 trace 的 `trace_outcome` 本身就是这两类 label 时，CLI 也会额外打印：

```text
trace_stop_aware_outcome=...
```

## 这次为什么不再加新的 query 参数

因为这轮的边界是：

1. 已有 `outcome` filter 已经能筛这两类 trace
2. 现有 `trace_outcome` 已经能显示单条 trace
3. 缺的是 dedicated aggregate/comparison counts

所以继续加 `stop-aware-outcome` 的新 filter / group-by，只会扩大接口面，却没有增加必要信息。

## 测试

新增 session 测试会直接锁：

- `stop_aware_outcome_counts`
- baseline `stop_aware_outcome_counts`
- `stop_aware_outcome_deltas`

验证命令：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 这一提交的边界

包含：

- stop-aware typed outcome 的 dedicated aggregate/comparison stats
- CLI 输出同步
- README 和本教程同步

不包含：

- 新的 runtime / planner policy
- 新的 query filter
- 新的 group-by 维度

所以这仍然是一刀很窄的“把已存在信号做成正式统计口径”的 slice。
