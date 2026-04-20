# 0140: 给 `resume_stop_reason + resumed_append_state` 再补一层 path 维度

这次提交继续沿着 resumed continuation 的分析主线做了一步很窄但有实际价值的推进：把上一轮刚补好的

- `resume_stop_reason`
- `resumed_append_state`

二元组合，再加上 `path` 做成三元 group-by。

也就是现在可以直接按：

```text
path + resume_stop_reason + resumed_append_state
```

来聚合 trace。

## 为什么这一步值得做

上一轮之后，我们已经能看见：

- `HistoryBasedConfirmation + none`
- `RepeatedContinuationPreservingConfirmation + single`
- `RepeatedContinuationPreservingConfirmation + multiple`

这些 stop pattern 本身。

但仍然缺一块关键上下文：它们发生在什么执行路径上？

对于 `xagents` 这种 runtime 来说，`knowledge`、`model`、`action` 路径的行为含义并不一样。

如果只看 stop reason 和 append state，不看 path，就会把下面两类情况混在一起：

- `knowledge + HistoryBasedConfirmation + none`
- `model + HistoryBasedConfirmation + none`

它们虽然 stop reason 一样，但实际系统行为可能完全不是一回事。

所以这一步的目标不是“再加一个 group-by 玩具”，而是把 stop pattern 放回执行路径上下文里。

## 这次改了什么

### 1. `PlanningTraceGroupBy` 新增三元组合

在 `crates/session/src/lib.rs` 里新增了：

```rust
PlanningTraceGroupBy::PathResumeStopReasonResumedAppendState
```

生成的 grouped key 形态是：

```text
path:knowledge|resume_stop_reason:HistoryBasedConfirmation|resumed_append_state:none
path:model|resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:single
path:model|resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:multiple
```

重点不是 key 长不长，而是这已经能直接表达“某种 stop pattern 在哪条 path 上出现”。

### 2. CLI 同步开放该 group-by

在 `crates/cli/src/main.rs` 里，这条维度也接进了 CLI enum 映射，所以现在可以直接：

```bash
xagents trace-search --group-by path-resume-stop-reason-resumed-append-state
```

这让它不是内部分析能力，而是用户可直接使用的 query 入口。

### 3. README 同步这条新的分析轴

README 这轮补的是一句很直接的解释：现在已经能区分 “`knowledge` 路径上的 history-based 收口” 和 “`model` 路径上的 repeated-append 收口”。

这句话其实就说明了这条 group-by 的真实用途。

## 测试怎么补的

这轮新增的是：

```rust
search_supports_path_resume_stop_reason_resumed_append_state_grouping
```

测试数据刻意构造了三条 trace：

1. `knowledge + HistoryBasedConfirmation + none`
2. `model + RepeatedContinuationPreservingConfirmation + single`
3. `model + RepeatedContinuationPreservingConfirmation + multiple`

断言的是：

- `grouped_by` 确实是新的三元维度
- 三种 grouped key 都准确出现

注意这轮没有继续扩张成 outcome 四维组合，也没有顺手再补 aggregate 字段。这个 slice 的边界很清楚：只加一个新的 path-aware 复合 group-by。

## 为什么先补 path，而不是先补 outcome

因为当前这条 resumed continuation 主线里，`path` 更接近系统行为原因，而 `outcome` 更接近系统行为结果。

在 stop provenance 这个问题上，先知道：

- 它发生在哪条 execution path

比先知道：

- 它最后落成什么 outcome

更适合作为下一跳。

这是一个常见的分析顺序：

1. 先补“原因侧上下文”
2. 再补“结果侧上下文”

所以这里先做 `path + ...` 是更自然的。

## 一个实现细节

这轮测试仍然沿用了这一段 session 搜索测试已经稳定使用的方式：

- 手动写 `trace-summaries/*.json`
- 再走 `search_planning_trace_summaries(...)`

这样做的好处是很现实的：

- 测试结构和周边 case 保持一致
- 不需要发明新的 helper
- 改动范围不会从“一个 group-by”膨胀成“顺手重构测试基建”

对于这种持续扩张的分析面，保持测试模式稳定非常重要。

## 验证命令

本次提交使用了这些验证：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 额外补充的入门知识

### 1. 为什么很多 query 维度会按 “单维 -> 二元 -> 三元” 这样慢慢长出来

因为是否值得升成正式维度，不是看“理论上能不能组合”，而是看：

- 单维信息是否已经不足以解释行为
- 二元组合是否已经被频繁手工 join
- 三元组合是否真的对应稳定的诊断问题

这里的 `path + resume_stop_reason + resumed_append_state` 就满足这第三条。

### 2. 为什么这类组合维度适合直接编码成明确枚举，而不是做任意字段笛卡尔积

因为当前 `trace-search` 的使用目标不是做无限自由度的数据仓库，而是做高信号、稳定、可读的工程诊断。

把“真的有分析价值”的组合维度编码成明确枚举，有两个好处：

- CLI 名字稳定，文档好写
- 测试可以精确锁住，不会因为过度泛化把行为边界搞模糊
