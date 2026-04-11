# 0052: 把 trace detail 变成显式 node 视图

这一步继续收口 `xagents trace <session-id> <trace-id>`。

目标很明确：

- 不继续扩 analytics
- 不引入新协议
- 只把 detail 输出从“原始事件转储”变成“可读的 observe / plan / execute / merge 节点序列”

对应提交主题：

- `CLI: show planning trace detail as typed nodes`

## 为什么上一版还不够

上一版已经做到了两件事：

1. `CoordinatorObservationRecorded` 进入 planning trace
2. trace summary 能统计 `trace_observations`

但 detail 视图还主要是这样：

```text
event[0]={...json...}
event[1]={...json...}
event[2]={...json...}
```

这有两个问题：

- 对机器友好，对人不友好
- 用户明明想看一条 trace 的执行骨架，却被迫先读事件协议细节

Claude Code 风格真正重要的是心智模型清楚：

`observe -> plan -> execute -> merge`

而不是让人先在 JSON 里自己拼这个流程。

## 这次怎么做

这一步把解释层放在 `session` crate，而不是直接写死在 CLI。

原因是：

- `session` 本来就负责 replay / trace 视图
- CLI 只应该负责展示，不应该自己理解一堆 event 语义

所以这次新增了两个类型：

```rust
pub struct PlanningTraceNode {
    pub index: usize,
    pub kind: PlanningTraceNodeKind,
    pub event_name: &'static str,
    pub summary: String,
}

pub enum PlanningTraceNodeKind {
    Observe,
    Plan,
    Execute,
    Merge,
}
```

然后给 `PlanningTraceRecord` 增加了：

```rust
pub fn nodes(&self) -> Vec<PlanningTraceNode>
```

这样 trace detail 的解释逻辑就集中在 `session`，CLI 只负责把 node 打出来。

## node 是怎么映射的

当前映射规则很保守，也很直接：

- `CoordinatorObservationRecorded` -> `Observe`
- `PlannerDecisionRecorded` -> `Plan`
- `CoordinatorPlanned` -> `Plan`
- `ToolCallRequested/Approved/Started/StdoutChunk/Completed/Failed/Denied` -> `Execute`
- `MessageMerged` -> `Merge`

这套映射的价值不在“分类多复杂”，而在“稳定”。

当前阶段最重要的是：

- 一眼看懂流程
- 不把 runtime 内部协议藏起来
- 也不要求用户先知道每种 event 的 schema

## 为什么 `Plan` 保留两类节点

这里没有把 `PlannerDecisionRecorded` 和 `CoordinatorPlanned` 硬合并成一个 node。

原因很简单：

- `PlannerDecisionRecorded` 代表 planner 真正产出的结构化决策
- `CoordinatorPlanned` 代表 coordinator 把它落成可执行 turn 的结果

它们逻辑上都属于 `plan` 阶段，但语义并不完全相同。

现在先把它们保留成两个 `plan` 节点，比过早压扁更稳。

后面如果真要做更紧凑的 UI，再决定要不要把它们聚合显示。

## summary 字段为什么要做截断

detail 视图虽然比 raw JSON 更可读，但也不能失控膨胀。

所以这次每个 node 都会生成一个简短 `summary`，并做有限长度截断。

这样做的原因是：

- tool 参数可能很长
- result summary 可能很长
- critic critique 也可能很长

如果不截断，detail 视图会再次退化成“另一种形式的原始转储”。

当前这个 `summary` 的定位不是完整取证，而是：

- 先帮助人快速理解当前 node 在干什么

真正需要完整内容时，后面还可以继续加更细的 detail/export 面。

## CLI 现在会怎么显示

现在执行：

```bash
xagents trace <session-id> <trace-id>
```

会优先打印：

```text
trace_id=...
events=5
nodes=5
node[0].kind=observe
node[0].event=CoordinatorObservationRecorded
node[0].summary=external_result kind=knowledge ...
node[1].kind=plan
node[1].event=PlannerDecisionRecorded
node[1].summary=path=Knowledge ...
```

这比之前直接看：

```text
event[0]={...}
```

更接近真正想看的 trace 结构。

## 为什么这一步仍然不算“做 UI”

因为它本质上还是协议解释层，不是展示壳工程。

这里解决的是：

- trace detail 是否有稳定的结构化语义

而不是：

- trace 页面漂不漂亮
- TUI 怎么排版
- 有没有交互折叠

顺序必须对：

1. 先有稳定 node 视图
2. 再讨论 richer CLI / TUI / GUI 展示

如果反过来做，很容易把 UI 写成一堆只适配当前事件样式的临时逻辑。

## 这次补的测试

这次新增了一个 session 测试，直接验证：

- trace 能导出 node 序列
- 第一个节点是 `Observe`
- 中间有 `Plan`
- 工具调用属于 `Execute`
- `MessageMerged` 属于 `Merge`

这类测试比只看 CLI 输出更稳，因为它锁的是 session 层的解释边界。

## 两个入门补充知识

### 1. “可回放”不等于“可读”

很多系统做到 event log 就停了，觉得既然都能 replay，就已经够好了。

但真实情况是：

- 能 replay 说明机器能重新计算
- 能读懂，才说明人能稳定调试

trace node 视图解决的就是“人能不能读懂”这一步。

### 2. 解释层最好放在领域边界稳定的位置

这次把 node 映射放进 `session`，而不是 CLI。

这背后的经验是：

- 谁最懂 replay/trace 语义，谁就该拥有解释层

如果把解释逻辑塞到 CLI，后面一旦有 daemon、GUI、remote API，就会重复写一遍。

把它放在 `session`，后续别的壳都能直接复用。

## 这次怎么验证

执行：

```bash
cargo fmt
cargo test
```

全部通过后，再提交这个 feature slice。
