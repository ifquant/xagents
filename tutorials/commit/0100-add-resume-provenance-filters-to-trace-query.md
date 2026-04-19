## 背景

上一轮已经把 resumed queue continuation 的来源收成了 `ResumeProvenance`，并写进：

- `TaskQueueRecorded`
- `SessionMemoryPacket`
- trace detail summary

但如果你想回答一个实际问题，比如：

- 哪些 traces 是用户显式 `continue` 触发的？
- 哪些 traces 是 low-budget preplanned wrap-up？
- 哪些 traces 是看完状态之后说一句 `go ahead` 才续跑的？

你还是得一条条点开 trace detail 看 summary，不够直接。

## 主要目标

把 `ResumeProvenance` 推进到 `PlanningTraceSummary` 和 query API，让 `trace` / `trace-search` 可以直接筛。

这一步的重点是：

1. summary 里保留最近一次 resume provenance
2. query 允许按 provenance 过滤
3. CLI 把这个参数直接暴露出来

## 改动概览

- `crates/session/src/lib.rs`
  - `PlanningTraceSummary` 新增 `resume_provenance`
  - `PlanningTraceQuery` 新增 `resume_provenance`
  - `TaskQueueRecorded { action=Resume }` 会把 provenance 回填进 summary
  - query 过滤逻辑现在支持按 provenance 精确匹配
  - 补了 `session_trace_query_filters_by_resume_provenance`
- `crates/cli/src/main.rs`
  - `trace` / `trace-search` 新增 `--resume-provenance`
  - trace summary 输出新增 `trace_resume_provenance=...`
- `README.md`
  - 同步记录 CLI 层已经能按 provenance 直接查 resumed traces

## 关键知识

### 为什么 summary 里放的是“最近一次 provenance”

一个 trace 里理论上可能出现多次 `Resume`，但目前这条主线更关心的是：

- 这条 trace 最近一次 resumed continuation 是怎么触发的

对现在的 CLI 查询来说，这已经足够有用，也能保持 summary 结构简单。  
如果后面真的需要做“一个 trace 里出现过哪些 provenance 的全集”，那再扩成集合或计数会更合理。

### provenance 过滤和 path/outcome 过滤是互补关系

- `path` 告诉你 planner 最后走了哪条执行路径
- `outcome` 告诉你 trace 最后收成什么结果
- `resume_provenance` 告诉你这条恢复链是怎么被重新点燃的

三者看的是不同层面。  
把 provenance 放进 query，不是重复已有过滤，而是把“恢复触发原因”补成可搜索维度。

## 补充知识

### trace detail 可见，不等于 query 层可用

这是 runtime/observability 里很常见的落差：

- 事件流里已经有信息
- detail view 也能看见
- 但 summary/index/query 里还没有

一旦信息只存在于 detail view，批量排查就会退化成人肉翻日志。  
所以这次不是继续加新事件，而是把已有 provenance 向上推到 summary/query 这层，补齐“可批量查”的能力。

## 验证

执行了以下验证：

```bash
cargo test -p xagents-session --lib session_trace_query_filters_by_resume_provenance -- --nocapture
cargo test -p xagents-session --lib planning_trace_nodes_expose_resume_queue_nodes -- --nocapture
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有给 provenance 新增单独的 sort 维度；目前先做过滤就足够支撑审计定位
- 这次也没有把 provenance 聚合进 cross-session aggregate stats；目前 aggregate 仍然以 count/time bucket 为主
