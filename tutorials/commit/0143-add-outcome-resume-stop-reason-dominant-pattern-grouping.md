# 0143: 给 stop provenance 和 dominant pattern 再补 outcome 视角

这次提交继续沿着 resumed continuation 的分析主线推进，但依然保持在一个很窄的 slice：把上一轮刚补好的

- `resume_stop_reason`
- `dominant_resume_confirmation_pattern`

组合维度，再加上 `outcome` 做成结果侧三元 group-by。

也就是说，现在可以直接按：

```text
outcome + resume_stop_reason + dominant_resume_confirmation_pattern
```

来聚合 trace。

## 为什么这一步值得单独做

上一轮之后，我们已经能直接看出：

- 某种 stop provenance
- 对应哪种 dominant confirmation interpretation

但还看不到一个很关键的结果面问题：

- 这种组合最终更常落成什么 outcome？

例如下面两种 trace，即使 stop provenance 和 dominant pattern 都不同，如果没有 outcome，就还是缺少“最终落点”这层信息：

- `HistoryBasedConfirmation + dominant HistoryBased/...`
- `RepeatedContinuationPreservingConfirmation + dominant LowBudget/...`

把 outcome 补进来之后，才能直接回答：

- 哪类 dominant stop-pattern 更常落成 `message_merged`
- 哪类 dominant stop-pattern 更常落成 `status_answered`

## 这次改了什么

### 1. `PlanningTraceGroupBy` 新增结果侧组合

在 `crates/session/src/lib.rs` 里新增了：

```rust
PlanningTraceGroupBy::OutcomeResumeStopReasonDominantResumeConfirmationPattern
```

它会产出这样的 grouped key：

```text
outcome:message_merged|resume_stop_reason:HistoryBasedConfirmation|dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp
outcome:status_answered|resume_stop_reason:RepeatedContinuationPreservingConfirmation|dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp
```

这条 key 的意义很直接：stop provenance、dominant interpretation、最终 outcome 三者终于被放到了同一个分析轴上。

### 2. CLI 同步开放该 group-by

在 `crates/cli/src/main.rs` 里，也同步加了 CLI 枚举和映射。

现在可以直接：

```bash
xagents trace-search --group-by outcome-resume-stop-reason-dominant-resume-confirmation-pattern
```

这让它成为正式的 CLI 能力，而不是内部实现细节。

### 3. README 同步这条结果侧分析轴

README 这轮补的是一句很直接的解释：现在可以看出不同 stop provenance 最后分别落成哪类 dominant confirmation outcome。

这句话本身就说明了这条组合的用途。

## 测试怎么补的

新增测试：

```rust
search_supports_outcome_resume_stop_reason_dominant_pattern_grouping
```

测试里构造了两条典型 trace：

1. `message_merged + HistoryBasedConfirmation + dominant HistoryBased/ResumedHistoryConfirmationFollowUp`
2. `status_answered + RepeatedContinuationPreservingConfirmation + dominant LowBudget/ResumedResumeConfirmationFollowUp`

断言的是：

- `grouped_by` 确实是新的结果侧组合维度
- 两条 grouped key 都准确出现

这里故意把第二条的 outcome 设成 `status_answered`，目的就是防止 outcome 维度只是名义存在，却没有真的参与分组。

## 为什么这一轮不顺手补 path + stop + dominant

因为当前这条主线已经有一个明确顺序：

1. 先补 stop provenance 和 dominant interpretation 的直接组合
2. 再补 outcome 这类结果侧上下文

这两步完成以后，dominant stop-pattern 已经有了“解释层 + 结果层”两种最有价值的视角。

如果继续马上补 `path + stop + dominant`，收益没有这一步直接，而且会让这轮的边界变得不够干净。

## 一个实现细节

测试仍然沿用当前 `session` 搜索测试的稳定写法：

- 手写 `trace-summaries/*.json`
- 再走 `search_planning_trace_summaries(...)`

这保持了两个工程上的好处：

- 周边 grouping 测试结构一致
- 不会为了一个新组合分组而额外重构测试基建

在这种持续扩张 query 面的仓库里，保持测试形态稳定很重要。

## 验证命令

本次提交使用了这些验证：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 额外补充的入门知识

### 1. 为什么一个组合维度经常要先补“解释层”，再补“结果层”

因为工程分析通常先需要知道：

- 系统为什么这么判断

然后才需要知道：

- 这个判断最后落成了什么结果

这两层都重要，但顺序通常不能颠倒。

### 2. 为什么这种 group-by 适合显式编码成枚举，而不是做任意多字段组合

因为这里的目标不是做一个通用分析数据库，而是做高信号、稳定、可验证的工程诊断入口。

显式枚举的好处是：

- CLI 名字稳定
- README 好写
- 测试能精确锁住行为

这比开放任意组合更符合当前仓库的工程节奏。
