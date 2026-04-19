## 背景

上一轮已经把 `dominant_resume_confirmation_pattern` 提升成了 runtime / planner 真正消费的协议字段。

这解决了行为层的问题：

- mixed resumed-confirmation history 不再互相覆盖
- runtime 和 planner 能沿用同一条 dominant pattern 做分流

但分析面还差一层：

- trace summary 里看不见这条 dominant pattern
- query / aggregate 也不能直接按它过滤或分组

这意味着新协议虽然已经影响行为，却还没有变成一等 replay 信号。

## 主要目标

把 `dominant_resume_confirmation_pattern` 接进 session/query/CLI 主路径：

1. `PlanningTraceSummary` 显式保存 dominant pattern
2. `PlanningTraceQuery` 可按 dominant source / dominant control kind 过滤
3. `trace-search` 支持 `dominant-resume-confirmation-pattern` 分组
4. aggregate / comparison 直接输出 dominant pattern 的 counts / deltas

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - `PlanningTraceSummary` 新增 `dominant_resume_confirmation_pattern`
  - `PlanningTraceQuery` 新增：
    - `dominant_resume_confirmation_source`
    - `dominant_resume_confirmation_control_kind`
  - `PlanningTraceAggregateStats` 新增：
    - `dominant_resume_confirmation_pattern_counts`
  - `PlanningTraceAggregateComparison` 新增：
    - `dominant_resume_confirmation_pattern_deltas`
  - `PlanningTraceGroupBy` 新增：
    - `DominantResumeConfirmationPattern`
  - summary / filter / aggregate / grouped-count 逻辑已全部接通
- 在 `crates/cli/src/main.rs` 中：
  - `trace` / `trace-search` 新增 dominant pattern 的 filter 参数
  - CLI 新增 `dominant-resume-confirmation-pattern` group-by
  - 输出里会直接打印 dominant pattern 的 trace / stats / delta
- 在测试中：
  - 补了一条 query filter 测试
  - 补了一条 grouped aggregate 测试

## 关键知识

### 1. “dominant pattern” 和 “resume_confirmation_source” 不是同一个东西

`resume_confirmation_source` 回答的是：

- 这条 trace 上观察到的是哪种 confirmation source

`dominant_resume_confirmation_pattern` 回答的是：

- 如果历史是混合的，系统最后决定优先沿用哪种 source + control kind 组合作为主模式

所以 dominant pattern 不是已有 source 字段的别名，而是更接近一条“策略结论”。

### 2. 把策略结论接进 query，价值在于对齐行为和回放

如果 runtime/planner 已经按 dominant pattern 行动，但 trace query 还只能看 history arrays，那回放时就会出现：

- 行为层已经有明确判断
- 分析层还要重新猜一次

把 dominant pattern 接进 query 后，回放和行为看到的是同一套语义。

## 补充知识

### 1. group-by 选 dominant pattern，而不是继续堆更多 source/kind 组合

之前已经有：

- `resume_confirmation_source + plan_control_kind`

这次再补 `dominant_resume_confirmation_pattern`，不是重复，而是把“分析原料”推进到“最终解释结果”。

前者更像观察值，后者更像系统实际采用的控制结论。

### 2. 过滤时拆成 source 和 control kind 两个参数更实用

CLI 上没有强行要求用户传一个复合结构体，而是拆成：

- `--dominant-resume-confirmation-source`
- `--dominant-resume-confirmation-control-kind`

这样更容易和现有 filter 组合，也更适合命令行使用。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

重点验证：

- dominant pattern 的 summary 回放
- dominant pattern 的 query filter
- dominant pattern 的 grouped aggregate
- CLI 参数和 group-by 映射可编译

## 未覆盖项

- 这次还没有为 dominant pattern 增加新的 sort 维度
- 也没有继续扩成 `path + dominant pattern` 或 `outcome + dominant pattern` 复合分组
- 当前重点是先把 dominant pattern 从行为层推进到 replay / query 的一等分析面
