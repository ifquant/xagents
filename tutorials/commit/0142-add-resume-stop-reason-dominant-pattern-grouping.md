# 0142: 把 stop provenance 和 dominant confirmation pattern 直接组合起来

这次提交继续沿着 resumed continuation 的分析主线往前推，但仍然控制在一个很窄的 slice 里：给 `trace-search` 增加

- `resume_stop_reason`
- `dominant_resume_confirmation_pattern`

这两个信号的正式复合分组能力。

也就是说，现在可以直接按：

```text
resume_stop_reason + dominant_resume_confirmation_pattern
```

来聚合 trace。

## 为什么这一步值得做

前几轮已经把 stop-pattern 分析分成了两种方向：

- `resume_stop_reason + resumed_append_state`
- 再分别补了 `path` 和 `outcome` 视角

这些都很有用，但它们回答的是：

- stop 是怎么发生的
- stop 前 append 累积到了什么程度
- stop 落在哪条 path / outcome 上

还缺的一块是：

- 系统最终把这条恢复确认链解释成了哪种 dominant pattern？

例如：

- `HistoryBasedConfirmation`
- `RepeatedContinuationPreservingConfirmation`

这类 stop reason 本身，和：

- `source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp`
- `source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp`

这种 dominant pattern，并不是一回事。

把它们组合起来，才可以直接看出：

- history-based stop 通常对应哪类 dominant confirmation pattern
- repeated-append stop 通常被系统归到哪种主模式

## 这次改了什么

### 1. `PlanningTraceGroupBy` 新增组合维度

在 `crates/session/src/lib.rs` 里新增了：

```rust
PlanningTraceGroupBy::ResumeStopReasonDominantResumeConfirmationPattern
```

它会产生这样的 grouped key：

```text
resume_stop_reason:HistoryBasedConfirmation|dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp
resume_stop_reason:RepeatedContinuationPreservingConfirmation|dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp
```

这条 key 的价值，不是“看起来更复杂”，而是 stop provenance 和 dominant interpretation 终于被放到了同一个分析轴上。

### 2. CLI 同步开放该 group-by

在 `crates/cli/src/main.rs` 里，同步加了 CLI 枚举和映射。

现在可以直接：

```bash
xagents trace-search --group-by resume-stop-reason-dominant-resume-confirmation-pattern
```

这样这条分析能力就不是内部专用，而是正式可用的 CLI 接口。

### 3. README 同步说明这条新分析轴

README 这轮补的是一句面向分析目标的描述：stop provenance 现在可以和“这条恢复确认链最终被系统解释成什么主模式”一起看。

这句话基本就概括了这轮的用途。

## 测试怎么补的

新增测试：

```rust
search_supports_resume_stop_reason_dominant_pattern_grouping
```

测试里构造了两条典型 trace：

1. `HistoryBasedConfirmation + dominant HistoryBased/ResumedHistoryConfirmationFollowUp`
2. `RepeatedContinuationPreservingConfirmation + dominant LowBudget/ResumedResumeConfirmationFollowUp`

断言的是：

- `grouped_by` 确实是新的组合维度
- 两条 grouped key 都正确出现

这个测试锁住的重点，不是 stop reason 本身，也不是 dominant pattern 本身，而是二者的组合逻辑。

## 为什么这轮不继续补 path/outcome 四维组合

因为这条主线现在更需要先回答一个核心问题：

- 某种 stop provenance，通常对应哪种 dominant confirmation interpretation？

这是一个“解释层”的组合问题。

而 `path/outcome + stop + dominant` 这种四维组合，虽然理论上也能做，但现在还不是最紧迫的一层。

先把 stop 和 dominant pattern 直接连起来，信号价值更高，复杂度也更可控。

## 一个实现细节

这轮测试依然保持当前 `session` 搜索测试的稳定写法：

- 手写 `trace-summaries/*.json`
- 再调用 `search_planning_trace_summaries(...)`

这样有两个现实好处：

- 和周围所有 grouping 测试风格一致
- 不会为了一个新 group-by 顺手引入新的 helper 或测试抽象

对这种持续扩张的 query 面来说，测试结构稳定本身就是工程质量的一部分。

## 验证命令

本次提交使用了这些验证：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 额外补充的入门知识

### 1. 为什么 stop provenance 和 dominant pattern 需要单独做一条组合维度

因为它们描述的是两个不同层次：

- `resume_stop_reason` 描述“为什么停”
- `dominant_resume_confirmation_pattern` 描述“系统把这条确认链解释成什么主模式”

单独看任何一个都不够，组合起来才更接近真实的控制面语义。

### 2. 为什么这里先补“解释层组合”，而不是继续扩 path/outcome

一个简单判断标准是：

- 如果新组合能直接回答“系统为什么这么判”

那它通常比继续补更多外部上下文维度更优先。

这轮就属于这种情况。它补的是解释层，而不只是再套一层外部视角。
