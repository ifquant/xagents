# 0051: 让 trace 直接显示 observation 节点

这一步不是在扩 analytics，而是在把刚落下来的 `CoordinatorObservationRecorded` 真正接进 trace/replay 视图。

对应提交主题：

- `Session: expose coordinator observation nodes in traces`

## 上一步之后还差什么

上一步已经把 `CoordinatorObservationRecorded` 写进事件流了。

但如果 `session` 层还继续只按这些事件分组：

- `PlannerDecisionRecorded`
- `CoordinatorPlanned`
- `ToolCall*`
- `MessageMerged`

那 trace 视图里仍然看不到 observe 阶段。

也就是说：

- 事件流里有了
- trace/replay 层却还没真正认它

这会让“事件协议变好了”但“用户看到的 trace 还没变好”。

## 这次怎么接

这一步做了两件事：

1. 让 `CoordinatorObservationRecorded` 进入 trace grouping
2. 让 summary 明确统计 observation node 数量

### 1. observation event 现在会带 trace id

如果 observation event 没有 trace id，`session` 层就只能靠“猜它应该属于谁”去归类。

这不是一个稳健方案。

所以这一步把事件改成：

```rust
ExecutionEvent::CoordinatorObservationRecorded {
    trace_id: Option<PlanningTraceId>,
    turn_index: u32,
    observation: PlannerObservation,
}
```

然后 runtime 会在 coordinator 拿到 planning 结果后，再落 observation event，并把已经生成好的 `trace_id` 一起写进去。

这样 `session` 层就不需要发明额外启发式了，直接沿用现有 trace grouping 规则即可。

### 2. summary 新增 `observation_count`

`PlanningTraceSummary` 这次新增了：

```rust
pub observation_count: usize
```

它的意义很简单：

- 不是把 observation 内容摘要一遍
- 只是让 trace list 能明确知道这条 trace 里有多少个 observe 节点

对现在这个阶段来说，这个信号已经足够有用。

## CLI 有什么变化

`crates/cli/src/main.rs` 里的 trace summary 输出现在会多一行：

```text
trace_observations=<n>
```

所以你在跑：

```bash
xagents trace <session-id>
```

时，除了原来的：

- `trace_request`
- `trace_path`
- `trace_instruction`
- `trace_outcome`
- `trace_events`

现在还能直接看到：

- `trace_observations`

这让 planning trace 更接近真正的：

`observe -> decide -> execute`

而不只是：

`decide -> execute`

## 为什么这一步不直接做“更漂亮的 trace UI”

因为当前更重要的是把协议和索引打通，而不是马上做一层展示壳。

如果现在就急着做 fancy UI，但底层 trace grouping 还认不出 observation node，那 UI 只是把旧缺口包装得更漂亮。

更稳的顺序应该是：

1. 事件里有 observation node
2. session 能把 observation node 正确归到 trace
3. summary 能显式统计 observation node
4. 最后再做 richer trace UI

这一步就是把前 3 步补齐。

## 这次测试补了什么

这次主要补了两类验证：

1. `session` fixture 里的 trace 现在包含 observation event

- `trace.events.len()` 从 3 变 4
- `summary.observation_count == 1`

2. runtime trace 测试里，`tool success -> replanning` 链现在要求 session 中出现 `CoordinatorObservationRecorded`

这证明：

- 不是只有 session 的手工 fixture 会认 observation
- 真实 runtime 路径也已经把这个节点落进 trace 了

## 两个入门补充知识

### 1. 不要让 session 层“猜 trace 归属”

如果一个事件理论上属于某条 trace，最好的做法通常是：

- 在事件里显式带 trace id

而不是让下游根据：

- turn index
- 相邻事件
- 事件顺序

去猜它归谁。

猜得再聪明，也没有显式标注稳。

### 2. summary 字段的价值不在“信息多”，而在“稳定可筛选”

像 `observation_count` 这种字段看起来简单，但非常适合后续：

- CLI 列表
- session query
- GUI trace table

因为它是：

- 小而稳定
- 不需要重放全事件流也能先看

这类字段往往比一大段字符串摘要更实用。

## 这次怎么验证

执行：

```bash
cargo fmt
cargo test
```

全部通过后，再提交这个 feature slice。
