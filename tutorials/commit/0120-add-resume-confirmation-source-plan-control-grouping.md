## 背景

上一轮我们已经让 frontloaded resumed confirmation 的上下文能进入 `PlanningTraceSummary`：

- `resume_confirmation_source`
- `status_answer_count`
- `plan_control_kind`

但 query/aggregate 层还差最后一个很实际的观察面：

- 你能分别 filter `resume_confirmation_source`
- 也能分别 group `plan_control_kind`
- 但还不能直接看“哪种 confirmation source 经常对应哪种 control kind”

这对分析 frontloaded confirmation pattern 还不够顺手。

## 主要目标

给 trace-search 增加一个直接的复合分组轴：

1. `resume_confirmation_source + plan_control_kind`
2. 不再要求先 filter 再手工拼 mental join
3. 能直接聚合出 frontloaded confirmation 的 typed pattern

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - `PlanningTraceGroupBy` 新增 `ResumeConfirmationSourcePlanControlKind`
  - aggregate/grouped-count 逻辑新增对应 key：
    - `resume_confirmation_source:<source>|plan_control_kind:<kind>`
- 在 `crates/cli/src/main.rs` 中：
  - `CliTraceGroupBy` 新增同名枚举值
  - `trace` / `trace-search` 可以直接用：
    - `--group-by resume-confirmation-source-plan-control-kind`
- 补了一条 session 测试：
  - 通过两条 frontloaded resumed confirmation traces
  - 直接断言 grouped counts 输出：
    - `HistoryBased + ResumedHistoryConfirmationFollowUp`
    - `LowBudget + ResumedLowBudgetConfirmationFollowUp`
- 在 `README.md` 中：
  - 同步说明这条新的聚合维度

## 关键知识

### 1. 复合 group-by 的价值在于“去掉脑内 join”

如果一个分析问题需要你先：

- 看 `resume_confirmation_source`
- 再看 `plan_control_kind`
- 然后自己在脑子里把它们拼起来

那它还不是真正的一等分析面。

这次补的就是把这层脑内 join 变成显式 grouped key。

### 2. `plan_control_kind` 单独存在，还不够看懂 resumed confirmation 分叉

因为：

- 同样是 confirmation follow-up
- source 不同，控制含义也可能不同

例如：

- `HistoryBased + ResumedHistoryConfirmationFollowUp`
- `LowBudget + ResumedLowBudgetConfirmationFollowUp`

它们在恢复策略里的语义并不完全一样，只看 kind 本身会把这层区别压扁。

## 补充知识

### 1. 新 group-by 复用了已经强化过的 summary，不需要再读底层 event 流

这次没有重新设计 event scan，而是直接利用：

- `PlanningTraceSummary.resume_confirmation_source`
- `PlanningTraceSummary.plan_control_kind`

这说明前一轮 summary 收口是值得的：上层分析能力可以直接建立在它之上。

### 2. grouped key 命名保持现有风格，便于后续继续组合

这里沿用现有 key 风格：

- `resume_confirmation_source:<...>|plan_control_kind:<...>`

这样如果以后继续扩成三维组合，也能和现有 `path|outcome|plan_control_kind` 的命名保持一致。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test
```

重点验证：

- 新的 `ResumeConfirmationSourcePlanControlKind` group-by
- CLI/enum 到 session query 的映射
- frontloaded confirmation pattern 的 grouped counts

## 未覆盖项

- 这次还没有新增更复杂的三维组合，例如 `path + source + control kind`
- 也没有增加新的过滤字段，当前重点是先补最直接的复合聚合轴
- 如果后面继续做，会更自然地往 frontloaded confirmation 的多维 comparison 分析延伸
