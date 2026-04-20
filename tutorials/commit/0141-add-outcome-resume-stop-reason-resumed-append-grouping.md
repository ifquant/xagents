# 0141: 给 stop-pattern 组合补上 outcome 视角

这次提交继续沿着 resumed continuation 的分析主线推进，不过范围依然很窄：把上一轮刚补好的

- `resume_stop_reason`
- `resumed_append_state`

组合维度，再加上 `outcome` 做成三元 group-by。

也就是说，现在可以直接按：

```text
outcome + resume_stop_reason + resumed_append_state
```

来聚合 trace。

## 为什么要补 outcome，而不是继续无限加维度

上一轮已经有了：

- `path + resume_stop_reason + resumed_append_state`

那一层回答的是：

- 这类 stop pattern 主要出现在什么执行路径上？

而这次的 `outcome + ...` 回答的是另一类问题：

- 这类 stop pattern 最后更常落成什么结果？

对 resumed continuation 来说，这两者是不同视角：

- `path` 更偏“原因侧上下文”
- `outcome` 更偏“结果侧上下文”

如果只补 path，不补 outcome，就还是缺一半图景。

## 这次改了什么

### 1. `PlanningTraceGroupBy` 新增 `OutcomeResumeStopReasonResumedAppendState`

在 `crates/session/src/lib.rs` 里，新加了：

```rust
PlanningTraceGroupBy::OutcomeResumeStopReasonResumedAppendState
```

它会产出这样的 grouped key：

```text
outcome:message_merged|resume_stop_reason:HistoryBasedConfirmation|resumed_append_state:none
outcome:message_merged|resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:single
outcome:status_answered|resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:multiple
```

这条 key 的价值在于：现在不仅知道“为什么 stop”，也知道“这种 stop 最后落成了什么结果”。

### 2. CLI 同步开放该 group-by

在 `crates/cli/src/main.rs` 里，也同步加了新的 enum 分支和映射。

现在可以直接：

```bash
xagents trace-search --group-by outcome-resume-stop-reason-resumed-append-state
```

这意味着 stop-pattern 的结果侧分析已经成为正式的 CLI 能力，而不是内部实现细节。

### 3. README 同步说明结果侧价值

README 这轮补的是一句很直接的话：现在可以看出 `message_merged` 型收口和 `status_answered` 型收口分别落在哪类 stop pattern 上。

这其实就是这条 group-by 的真实用途。

## 测试怎么补的

本次新增测试：

```rust
search_supports_outcome_resume_stop_reason_resumed_append_state_grouping
```

测试里构造了三条 trace：

1. `message_merged + HistoryBasedConfirmation + none`
2. `message_merged + RepeatedContinuationPreservingConfirmation + single`
3. `status_answered + RepeatedContinuationPreservingConfirmation + multiple`

断言的是：

- `grouped_by` 确实是新的三元维度
- 三种 grouped key 都准确出现

这里有意让第三条 trace 的 outcome 变成 `status_answered`，就是为了确保 outcome 维度不是名义上存在，而是真的参与了分组。

## 为什么这一轮不顺手补四维组合

因为这条主线目前最重要的是保持“每一步都有明确分析增益”，而不是一口气把所有笛卡尔积都做出来。

当前顺序很自然：

1. 先有 `resume_stop_reason`
2. 再和 `resumed_append_state` 做二元组合
3. 再分别补 `path` 视角和 `outcome` 视角

到这里，stop-pattern 的原因侧和结果侧都已经有了正式入口。

如果下一步还要继续扩，应该先看这两条三元组合是否已经足够支持实际分析，而不是机械地继续长成四维。

## 一个实现细节

这轮测试依然沿用了当前 session 搜索测试的稳定写法：

- 直接写 `trace-summaries/*.json`
- 再调用 `search_planning_trace_summaries(...)`

这保持了几个好处：

- 与周边所有 resumed-append / confirmation grouping 测试形态一致
- 不需要为一个新分组再引入新的 helper
- 修改边界非常清楚，不会把“加一个 group-by”演变成“重构测试基建”

## 验证命令

本次提交使用了这些验证：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 额外补充的入门知识

### 1. 为什么分析维度常常要同时有 path 版和 outcome 版

因为它们解决的是两类不同问题：

- path 版回答“这个模式通常从哪里来”
- outcome 版回答“这个模式最后通常落到哪里去”

如果系统行为复杂，这两者通常都需要。

### 2. 为什么这种 group-by 适合直接把 key 编码成长字符串

因为当前 `trace-search` 的 grouped 输出主要服务于：

- CLI 直接浏览
- aggregate/comparison 快速对照
- 测试里明确断言

在这种上下文下，长但稳定、可 grep、可直接读懂的 key，往往比额外的结构化封装更实用。
