# 0048: 给 planner 一个统一的 context packet

这一步的目标，是把 planner 的输入从“有时是原始 request，有时是 observation JSON，有时又只是字符串拼接”收口成一个统一协议。

对应提交主题：

- `Core: add planner context packet`

## 为什么这一步值得做

前面的 runtime 已经把很多控制路径都 typed 化了：

- `ExternalObservationRequest`
- `ToolFailureObservation`
- `ReviewObservation`
- `CriticReviewObservation`
- `PermissionDeniedObservation`
- `TimeoutObservation`

但 planner 真正收到的输入仍然不统一：

- 初始请求时，收到的是普通文本
- follow-up 时，收到的是某个 observation 的 JSON
- resumed 时，额外上下文又藏在 `planner_prompt` 里

这种状态会带来一个实际问题：

- `PlannerDecisionRecorded.request` 里看到的内容，不一定真的是 planner 的完整输入

也就是说，回放时你以为自己在看 planner 当时的上下文，其实只看到了被截断的一部分。

## 这次新增了什么

在 `crates/core/src/lib.rs` 里新增了：

```rust
pub struct PlannerContextPacket {
    pub request: String,
    pub originating_request: Option<String>,
    pub observation_kind: String,
    pub observation: Value,
    pub remaining_steps: u32,
    pub remaining_tool_calls: u32,
    pub timeout_secs: u64,
    pub critic_review_mode: CriticReviewMode,
}
```

这几个字段分别解决不同问题：

- `request`: planner 当前真正要判断的逻辑请求
- `originating_request`: 这次 follow-up 是从哪个原请求演化来的
- `observation_kind`: 让 planner 知道当前处于哪种控制路径
- `observation`: 具体结构化 observation
- `remaining_steps` / `remaining_tool_calls`: 最小 budget pressure
- `timeout_secs` / `critic_review_mode`: 最小执行约束

## runtime 现在怎么用它

这次没有改 `PlannerRouter` trait，而是在 runtime 里统一包了一层 packet。

也就是说：

- 初始输入会包成 `observation_kind = "initial-input"`
- resumed 输入会包成 `observation_kind = "resumed-input"`
- tool success / brain success / review / critic review / deny / timeout 都会包成对应 packet

这样 planner 的输入协议终于统一了。

## 为什么 `PlannerDecisionRecorded.request` 也要一起改

如果 runtime 已经把 packet 传给 planner，但事件流里还继续记旧 request，就会出现一个很糟的现象：

- planner 的真实输入是 A
- event log 里记录的却是 B

这会直接破坏：

- replay
- planner 审计
- 路由质量比较

所以这一步顺手把 `PlannerDecisionRecorded.request` 也改成记录 packet 本身。  
以后你在 trace 里看到的，就是 planner 真的收到的输入。

## 一个容易踩的行为细节

这次还修了一个很关键的 routing 细节：

- 对于 `Model` follow-up，如果当前 request 是外部结果后的 packet
- runtime 不能把 worker prompt 降回裸 `request`
- 必须把整个 packet 继续交给 model

否则 model 根本看不到 observation，也就不可能做真正的 follow-up 决策。

所以现在的策略是：

- `initial-input` / `resumed-input` 且无 rewrite：worker 收到逻辑 request
- 外部结果 follow-up 且无 rewrite：worker 收到完整 packet

这就是为什么这一步之后，某些测试输出重新变成了：

- `model provider placeholder ... request: { ...PlannerContextPacket... }`

这是正确的，因为 model 现在终于看到了完整上下文。

## heuristic / model-backed planner 都做了兼容

这一步不是只照顾 model-backed router。

`crates/runtime/src/lib.rs` 里的 heuristic planner 也补了 packet 解析：

- 会先尝试拆 `PlannerContextPacket`
- 再基于 packet 的 `request` / `observation` 做旧逻辑判断

`crates/brains/src/lib.rs` 里的 built-in model-backed planner 也同步支持：

- packet 包裹的 timeout observation
- packet 包裹的 control observation
- packet 包裹的 critic review observation

所以这一步不是“只给未来留接口”，而是当前默认执行链已经真的在用它。

## 这次测试重点

这一步最重要的测试不是“能不能 serialize 一个 struct”，而是三件事：

1. `PlannerContextPacket` 自身 round-trip 正常
2. built-in planner 能识别 packet 包裹的 observation
3. runtime 事件流里 `PlannerDecisionRecorded.request` 已经是 packet，而不是旧字符串

这第三点尤其关键，因为它证明：

- 协议真的进入执行链了
- 不是只停留在 `core` 里的“类型存在”

## 两个入门补充知识

### 1. typed observation 不等于统一上下文

很多系统做到这里会误以为“我已经有很多 typed observation，所以 planner 输入已经很结构化了”。

其实不是。

只有当 planner 收到的是：

- 同一层级的统一 envelope

而不是：

- 有时是 request
- 有时是 observation
- 有时是 prompt 拼接

你才能说“planner 上下文协议开始稳定了”。

### 2. 审计日志最怕“记录的不是实际输入”

很多可回放系统的问题，不在于没写日志，而在于：

- 写了日志
- 但写的是人类觉得“差不多”的字段
- 不是组件真正消费的输入

一旦出现这种偏差，后面做 replay、debug、质量对比时都会被误导。

## 这次怎么验证

执行：

```bash
cargo fmt
cargo test
```

全部通过后，再提交这一个 feature slice。
