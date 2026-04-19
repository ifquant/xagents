# 0134 Add Resume Confirmation Source Resumed Append Grouping

这一提交继续收口 `resume-append-plan` 的分析面。

前一轮里，`session` 已经能把 `Append` 型恢复续跑单独记成 `resume-append-plan`，并且 `PlanningTraceSummary` / aggregate 里也已经有了 `resumed_append_count` 与 `resumed_append_state`（`none` / `single` / `multiple`）。但如果想回答一个更实际的问题：

- 哪种 `resume_confirmation_source` 更容易落成 `single append`
- 哪种来源更容易反复追加成 `multiple append`
- 这些模式最终更常出现在什么 path / outcome 上

之前还得手工把两组 grouped query 拼起来看。

## 这次改了什么

主要改动都在 `crates/session/src/lib.rs` 和 `crates/cli/src/main.rs`。

### 1. 给 `PlanningTraceGroupBy` 新增三种复合维度

新增：

- `ResumeConfirmationSourceResumedAppendState`
- `PathResumeConfirmationSourceResumedAppendState`
- `OutcomeResumeConfirmationSourceResumedAppendState`

它们分别表示：

- `resume_confirmation_source + resumed_append_state`
- `path + resume_confirmation_source + resumed_append_state`
- `outcome + resume_confirmation_source + resumed_append_state`

这样 `session` 聚合层就能直接把“恢复确认来源”和“append 形态”组合起来统计。

### 2. 在 grouped key 生成里直接产出复合 key

聚合时会先得到：

- `resume_confirmation_source_key`
- `resumed_append_state_key`
- 以及已有的 `path_key` / `outcome_key`

然后生成类似：

```text
resume_confirmation_source:LowBudget|resumed_append_state:single
path:model|resume_confirmation_source:LowBudget|resumed_append_state:multiple
outcome:message_merged|resume_confirmation_source:HistoryBased|resumed_append_state:none
```

这让查询结果可以直接表达：

- 低预算确认更常是单次 append 还是多次 append
- history-based 确认是否更容易根本不 append
- 某类 append 模式最终更常在哪种 outcome 上结束

### 3. CLI 公开这组三个新 group-by 入口

`crates/cli/src/main.rs` 里的 `CliTraceGroupBy` 同步增加了对应枚举，并映射回 `PlanningTraceGroupBy`。

因此 `xagents trace-search` 现在可以直接使用：

- `resume-confirmation-source-resumed-append-state`
- `path-resume-confirmation-source-resumed-append-state`
- `outcome-resume-confirmation-source-resumed-append-state`

不需要再先跑一组 source 统计，再跑一组 append 统计，最后自己脑内 join。

## 为什么这样做

`resume_confirmation_source` 和 `resumed_append_state` 各自独立时，都只能回答一半问题：

- source 只能告诉你“这条恢复确认来自哪里”
- append state 只能告诉你“这条 trace 发生了几次 append”

但 runtime / planner 的真实 continuation 行为，关心的是这两者的组合。把它们收成正式复合维度之后，后续如果要把这些模式进一步回流给 policy，也有了更稳定的分析口径。

## 验证

我补了三条 session 侧测试：

- `search_supports_resume_confirmation_source_resumed_append_state_grouping`
- `search_supports_path_resume_confirmation_source_resumed_append_state_grouping`
- `search_supports_outcome_resume_confirmation_source_resumed_append_state_grouping`

并跑了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

全部通过。
