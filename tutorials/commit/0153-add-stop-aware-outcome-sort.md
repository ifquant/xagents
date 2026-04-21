# 0153: 给 stop-aware outcome 补诊断排序

这一提交继续沿 stop-aware outcome 的分析面往前推，但仍然保持最小边界。

上一轮已经有：

- `trace_outcome=history-based-clean-stop`
- `trace_outcome=repeated-continuation-preserving-stop`
- `stats_stop_aware_outcome_*`
- `--group-by stop-aware-outcome`

但如果一批 trace 里混着普通 outcome、history-based clean stop 和 repeated continuation-preserving stop，用户仍然要自己扫结果列表。

所以这一刀只补一个排序入口：

```bash
xagents trace-search --sort stop-aware-outcome
```

## 排序规则

排序不是简单字母序，而是诊断优先级：

1. `repeated-continuation-preserving-stop`
2. `history-based-clean-stop`
3. 其他 / unknown outcome

同一类里再按 `last_updated_at_ns` 倒序排。

原因是 repeated continuation-preserving stop 通常意味着系统已经明确决定“不要继续延长 queue”，诊断价值比普通 clean stop 更高。

## 这次改了什么

### 1. `PlanningTraceSort::StopAwareOutcome`

`crates/session/src/lib.rs` 新增了一个 sort variant，并让 session-local trace 查询与跨 session trace-search 都使用同一套 ranking helper。

### 2. CLI 新增 `--sort stop-aware-outcome`

`crates/cli/src/main.rs` 只做 enum plumbing：

```bash
xagents trace <session-id> --sort stop-aware-outcome
xagents trace-search --sort stop-aware-outcome
```

### 3. Focused test

新增测试会构造四条 trace：

- 普通 `message_merged`
- `history-based-clean-stop`
- 较旧的 `repeated-continuation-preserving-stop`
- 较新的 `repeated-continuation-preserving-stop`

然后确认排序结果是：

1. 较新的 repeated stop
2. 较旧的 repeated stop
3. history-based clean stop
4. 普通 outcome

## 为什么不继续扩 query

因为这轮缺的不是更多筛选维度，而是“诊断时先看谁”。

已有字段已经足够：

- 要筛选可以用 `--outcome`
- 要统计可以看 `stats_stop_aware_outcome_*`
- 要聚合可以用 `--group-by stop-aware-outcome`

所以只补排序，是最小且可解释的一刀。

## 验证

```bash
cargo fmt
cargo test -p xagents-session --lib session_trace_query_sorts_by_stop_aware_outcome -- --nocapture
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 边界

包含：

- stop-aware outcome sort
- CLI sort enum plumbing
- README / tutorial 同步

不包含：

- 新 filter
- 新 composite group-by
- runtime / planner policy 变化
- core protocol 变化
