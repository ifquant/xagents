## 背景

上一轮已经把 memory-based resumed status-check 单独落成了：

- `ExecutionEvent::StatusAnswerRecorded`

这样 trace detail 里已经能看出：

- 这不是普通 `MessageMerged`
- 这是 runtime 直接用 memory 生成的状态答复

但如果只停在事件层，还不够实用。真正做行为分析或后续 policy 调优时，还是希望直接回答这些问题：

- 哪些 trace 主要是在“问当前状态”
- 哪些 session 有大量 status answer
- 哪些 continuation 根本没继续执行，只是在消耗状态查询回合

## 主要目标

- 把 `StatusAnswerRecorded` 推进到 `PlanningTraceSummary`
- 让 `trace` / `trace-search` 能直接按 status answer 数量过滤和排序
- 让 aggregate stats 能直接统计 status answer 总量和涉及的 traces

## 改动概览

- `crates/session/src/lib.rs`
  - `PlanningTraceSummary` 新增 `status_answer_count`
  - `PlanningTraceQuery` 新增 `status_answer_min/max`
  - `PlanningTraceSort` 新增 `StatusAnswers`
  - aggregate stats 新增：
    - `status_answer_total`
    - `status_answer_traces`
- `crates/cli/src/main.rs`
  - `xagents trace` / `xagents trace-search` 新增 status answer 过滤参数
  - CLI summary 和 aggregate 输出新增 status answer 统计
- `README.md`
  - 同步说明 query 层已经认识 `status_answer_count`

## 关键知识

### 1. “有专门事件” 和 “可查询” 是两回事

很多系统做到这一步就停了：

- 事件流里有细粒度事件
- 但 summary/index/query 还不知道它们的意义

这样一来，每次做分析都得重新扫事件流。  
这次的重点就是把 `StatusAnswerRecorded` 从“底层协议”抬升到“日常查询信号”。

### 2. count 型信号比 outcome 型信号更稳

`status_answered` 这种 outcome 很有用，但它只能回答：

- 这条 trace 最终是不是以状态答复收尾

而 `status_answer_count` 能回答更细的问题：

- 一条 trace 里发生了几次状态答复
- 某类 trace 是否频繁停在“问状态”而不是继续执行

对于后续调 continuation policy，这种 count 信号通常比单一 outcome 更有价值。

## 补充知识

### query 能力最好和 summary 一起长

如果只加 summary 字段，不加 query/sort：

- CLI 还是只能把所有 trace 全列出来
- 你还是得肉眼找

如果只加 query，不加 aggregate：

- 你能筛，但很难看全局趋势

这类信号最好一次性打通：

- summary
- query filter
- sort
- aggregate

这样后面做 runtime policy 调整，数据面就已经够用了。

## 验证

本次实际跑过：

```bash
cargo test -p xagents-session --lib session_trace_query_filters_and_sorts_by_status_answer_count -- --nocapture
cargo test -p xagents-session --lib aggregate_stats_support_time_buckets_and_top_n -- --nocapture
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有新增 `status-answer` 专属 trace node kind
- 这次没有让 runtime policy 直接消费 `status_answer_count`
- 这次没有改 `brains`、`tools`、`protocol` 的主逻辑
