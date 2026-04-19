## 背景

上一轮已经把 `dominant_resume_confirmation_pattern` 接进了：

- `PlanningTraceSummary`
- query filter
- aggregate / comparison
- 单独的 `dominant-resume-confirmation-pattern` group-by

这让我们终于可以直接看见 mixed resumed-confirmation history 最后被系统解释成哪条主模式。

但分析面还是偏平：

- 只能单独统计 dominant pattern
- 不能直接看它和 `path` 的关系
- 也不能直接看它和 `outcome` 的关系

这会导致一个常见问题：

- 我知道系统最后偏向 `HistoryBased`
- 但我还得再手工去 join “它一般落在哪条执行路径上” 或 “它最后通常收尾成什么 outcome”

## 主要目标

把 dominant pattern 从单维统计推进成复合分析轴：

1. 新增 `path + dominant_resume_confirmation_pattern`
2. 新增 `outcome + dominant_resume_confirmation_pattern`
3. 让 `trace-search` 直接支持这两类 group-by
4. 用测试锁住 grouped key 的具体语义

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - `PlanningTraceGroupBy` 新增：
    - `PathDominantResumeConfirmationPattern`
    - `OutcomeDominantResumeConfirmationPattern`
  - grouped-count 生成逻辑新增两类 key：
    - `path:<name>|dominant_resume_confirmation_pattern:source:...|control_kind:...`
    - `outcome:<name>|dominant_resume_confirmation_pattern:source:...|control_kind:...`
  - 新增两条 session tests：
    - `search_supports_path_dominant_resume_confirmation_pattern_grouping`
    - `search_supports_outcome_dominant_resume_confirmation_pattern_grouping`
- 在 `crates/cli/src/main.rs` 中：
  - `CliTraceGroupBy` 新增两个对应枚举
  - CLI group-by 映射同步接通
- 在 `README.md` 中：
  - 补充说明 dominant pattern 已经可以和 path / outcome 直接做复合聚合

## 关键知识

### 1. dominant pattern 是“最终解释结果”，不是普通标签

`resume_confirmation_source` 更像观察值：

- 这条 trace 上出现了哪种 source

`dominant_resume_confirmation_pattern` 更像系统结论：

- 当历史混合时，最终采用哪条 source + control kind 作为主模式

所以把 dominant pattern 和 `path` / `outcome` 组合，价值不只是“多一列”，而是把：

- 系统最终解释
- 实际执行路径
- 实际收尾结果

放到同一个聚合键里。

### 2. 复合 grouping 比事后手工 join 更稳

如果只提供单维 dominant pattern 统计，后续分析往往会变成：

1. 先查 dominant pattern
2. 再单独查 path 或 outcome
3. 最后自己脑内或脚本里拼起来

这既慢，也容易把不同 trace 的统计结果拼错。

直接提供复合 group-by，等于把分析边界固化进协议层，后续 replay 和指标对比都更稳定。

## 补充知识

### 1. 为什么这次先补 `path` 和 `outcome`，不先补三维组合

这一步先收的是最常见的两个问题：

- dominant pattern 通常走哪条 path？
- dominant pattern 通常落成什么 outcome？

先把这两个常用分析轴做实，比直接再冲三维组合更划算，因为：

- 语义更直接
- 测试更清楚
- CLI 使用成本也更低

三维组合可以等确认这两个维度确实常用后再继续扩。

### 2. grouped key 需要把 dominant pattern 保持成完整结构

这里没有只写 `HistoryBased` 或 `LowBudget`，而是继续保留：

- `source`
- `control_kind`

因为 dominant pattern 真正表达的是这两个量的组合。如果只保留 source，像：

- `HistoryBased + ResumedHistoryConfirmationFollowUp`
- `HistoryBased + ResumedResumeConfirmationFollowUp`

这样的差异就会被抹平。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

重点验证：

- path + dominant pattern grouped key 生成正确
- outcome + dominant pattern grouped key 生成正确
- CLI 的 group-by 枚举与 session 层保持一致

## 未覆盖项

- 这次还没有补 `path + outcome + dominant pattern` 三维组合
- 也没有把 dominant pattern 继续拉回 runtime/planner 的新行为分支
- 当前目标只是把 dominant pattern 的 query / aggregate 分析面从单维推进到常用复合维度
