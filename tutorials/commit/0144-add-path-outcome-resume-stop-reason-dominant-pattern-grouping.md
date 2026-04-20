# 0144: 把 stop provenance 和 dominant pattern 收成完整四维诊断轴

这次提交继续沿着 resumed continuation 的分析主线推进，但目标仍然非常明确：把前几轮已经分开补齐的几个关键分析维度，正式收成一条完整的四维 group-by：

- `path`
- `outcome`
- `resume_stop_reason`
- `dominant_resume_confirmation_pattern`

也就是说，现在可以直接按：

```text
path + outcome + resume_stop_reason + dominant_resume_confirmation_pattern
```

来聚合 trace。

## 为什么这一步是自然收口

前几轮已经分别补齐了这些能力：

- `resume_stop_reason + dominant_resume_confirmation_pattern`
- `outcome + resume_stop_reason + dominant_resume_confirmation_pattern`
- `path + outcome + dominant_resume_confirmation_pattern`

到这里，如果还缺 `path + outcome + resume_stop_reason + dominant_resume_confirmation_pattern`，实际分析时就还是得手工把两条 grouped 结果脑内拼回去。

也就是说：

- stop provenance
- dominant interpretation
- execution path
- final outcome

这四个面其实已经都存在了，只是还没有被收进同一条诊断轴里。

所以这一轮不是“再加一个花哨维度”，而是在把已经成熟的几个分析面真正收口成一个完整视图。

## 这次改了什么

### 1. `PlanningTraceGroupBy` 新增四维组合

在 `crates/session/src/lib.rs` 里，新加了：

```rust
PlanningTraceGroupBy::PathOutcomeResumeStopReasonDominantResumeConfirmationPattern
```

它会生成这样的 grouped key：

```text
path:model|outcome:message_merged|resume_stop_reason:HistoryBasedConfirmation|dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp
path:knowledge|outcome:status_answered|resume_stop_reason:RepeatedContinuationPreservingConfirmation|dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp
```

这条 key 的意义很直接：现在已经能一次性看出

- 走了哪条 path
- 落成了什么 outcome
- 为什么 stop
- 系统最终把它解释成什么 dominant confirmation pattern

### 2. CLI 同步开放这个 group-by

在 `crates/cli/src/main.rs` 里，这条四维组合也同步接进了 CLI 枚举和映射。

现在可以直接：

```bash
xagents trace-search --group-by path-outcome-resume-stop-reason-dominant-resume-confirmation-pattern
```

这意味着它不是内部能力，而是正式的用户接口。

### 3. README 同步说明“完整诊断轴”已经可用

README 这轮补的是一句面向使用目的的描述：现在已经能直接定位“哪条路径上的哪种 dominant confirmation，最终因什么 stop reason 落成什么结果”。

这基本就是这条四维组合存在的理由。

## 测试怎么补的

新增测试：

```rust
search_supports_path_outcome_resume_stop_reason_dominant_pattern_grouping
```

测试里构造了两条典型 trace：

1. `path:model + outcome:message_merged + HistoryBasedConfirmation + dominant HistoryBased/ResumedHistoryConfirmationFollowUp`
2. `path:knowledge + outcome:status_answered + RepeatedContinuationPreservingConfirmation + dominant LowBudget/ResumedResumeConfirmationFollowUp`

断言的是：

- `grouped_by` 确实是新的四维组合
- 两条 grouped key 都准确出现

这里故意让两条 trace 在 path、outcome、stop reason、dominant pattern 上都不同，这样才能确保四个维度都真的在参与分组，而不是某一个只是挂名。

## 为什么这轮不继续往更高维度膨胀

因为到这里，这条主线已经形成一个完整闭环：

- path
- outcome
- stop provenance
- dominant interpretation

再往上继续加别的维度，就很容易进入“维度笛卡尔积大于实际分析价值”的阶段。

所以这一步更像是一个收口点，而不是继续无节制扩张的开始。

## 一个实现细节

测试依然沿用当前 `session` 搜索测试的一致写法：

- 手写 `trace-summaries/*.json`
- 再调用 `search_planning_trace_summaries(...)`

这样做的好处很现实：

- 和周边 grouping 测试结构一致
- 不需要为一个新 group-by 引入新的 helper
- 测试边界非常清楚，避免一轮小改动把测试基建也牵进去

## 验证命令

本次提交使用了这些验证：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 额外补充的入门知识

### 1. 什么时候一个分析维度组合算“收口完成”

一个简单判断标准是：

- 你已经不再需要把两到三条 grouped query 的结果手工拼起来
- 单条 grouped key 已经足以表达完整诊断结论

这里的四维组合就满足这个条件。

### 2. 为什么四维组合这里是合理的，但再继续加更多维度就未必合理

因为这四个维度对应的是四种互补而核心的语义：

- 过程路径
- 最终结果
- 停止原因
- 主解释模式

它们共同组成一条完整的控制面诊断链。

如果继续叠更多维度，通常就要重新问一句：

- 这还是在增强诊断能力，还是只是在制造更复杂的 grouped key？

这一轮之前，这个问题的答案还是“增强诊断能力”；再往后就需要更谨慎了。
