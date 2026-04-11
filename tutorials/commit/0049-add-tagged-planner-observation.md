# 0049: 把 planner packet 里的 observation 收成 tagged union

这一步是对上一个 `PlannerContextPacket` 提交的继续收口。

对应提交主题：

- `Core: add tagged planner observation`

## 上一步还不够在哪里

虽然上一版已经把 planner 输入统一包进了 `PlannerContextPacket`，但 packet 里最关键的字段其实还是松的：

```rust
pub observation: Value
```

这意味着：

- runtime 知道这里面应该放 observation
- planner 也知道这里面应该有 observation
- 但两边都还要再做一次“把 JSON 重新 parse 成真实类型”的工作

这种设计只比“直接传裸字符串”好一点，但还没有真正形成跨层共享的强类型协议。

## 这次新增了什么

在 `crates/core/src/lib.rs` 里新增了：

```rust
pub enum PlannerObservation {
    InitialInput,
    ResumedInput { ... },
    ExternalResult(ExternalObservationRequest),
    ToolFailure(ToolFailureObservation),
    ReviewRequest(ReviewObservation),
    CriticReview(CriticReviewObservation),
    PermissionDenied(PermissionDeniedObservation),
    Timeout(TimeoutObservation),
}
```

然后把：

```rust
pub observation_kind: String,
pub observation: Value,
```

收成：

```rust
pub observation: PlannerObservation,
```

这一步的意义是：

- packet 自己就能表达“这是哪种控制路径”
- 不再需要一份平行的 `observation_kind` 字符串
- 不再需要每层把 `Value` 再 parse 回 struct

## 为什么 tagged union 比 `kind + payload` 更稳

`kind + payload` 的问题是：

- `kind` 和 `payload` 可以失配
- 代码里总会出现“先看 kind，再手动 parse payload”的重复逻辑
- 一旦某一层漏改，就会形成隐藏 bug

而 tagged union 的优势是：

- 类型系统保证 `kind` 和 payload 一起变
- 编译期就能知道哪些分支没处理
- runtime / brains / tests 可以共享同一套 match 逻辑

对 agent runtime 这种控制路径很多的系统来说，这种收益非常实际。

## runtime 里改了什么

`crates/runtime/src/lib.rs` 里主要做了三件事：

1. `planner_context_packet(...)` 改成直接接 `PlannerObservation`
2. `replan_original_request(...)` 和 `is_external_result_follow_up(...)` 改成直接 `match` enum
3. tests 里的 `ReplanningTestRouter` 也不再反序列化裸 JSON，而是直接按 `PlannerObservation` 分支判断

这带来的一个直接效果是：

- `permission deny`
- `timeout`
- `critic review`
- `tool failure`

这些 follow-up 分支在 runtime 里不再靠“先序列化成 JSON，再反序列化回来”串起来了。

## brains 里改了什么

`crates/brains/src/lib.rs` 的 built-in planner 以前会做很多这种事情：

- 从 packet 里拿出 `Value`
- 序列化成字符串
- 再 `serde_json::from_str::<SomeObservation>(...)`

现在这层逻辑收成了：

- 如果 packet observation 已经是 `PlannerObservation::Timeout(...)`
- 就直接按 timeout 分支处理

只有兼容老输入时，才还会接受单独 observation JSON。

这就把“新协议主路径”和“旧兼容路径”清楚分开了。

## 一个很重要的副作用

因为 `InitialInput` 和 `ResumedInput` 现在也成了 `PlannerObservation` 变体，所以 packet 本身已经能完整表达：

- 我是第一次请求
- 还是恢复后的请求
- 恢复时有没有 summary
- 当前 active event 数量
- 之前完成了多少 turn

也就是说，planner 看到的上下文终于是“一份协议”，而不是：

- 一半在 request
- 一半在 `observation_kind`
- 一半在 `planner_prompt`

当然，`planner_prompt` 仍然存在，但它现在更像额外上下文，而不是协议主干。

## 这次测试为什么重要

这一步很容易写成“类型改了，测试也跟着机械改了”，但那种改法价值不大。

这次真正有价值的点是：

- core 测了 packet round-trip
- brains 测了 packet 包裹 timeout observation 的 planner 识别
- runtime 测了 packet 进入真实控制路径后，原有 replanning / follow-up 行为没有回归

这说明它不是“只把类型名换了”，而是把真实执行链的中间协议换成了强类型版本。

## 两个入门补充知识

### 1. `serde_json::Value` 往往是一个过渡态，不该是最终协议

在 Rust 项目里，`Value` 很适合快速试验，但如果一个字段已经成为：

- 多个 crate 共用
- 要写日志
- 要做 replay
- 要做 router 决策

那它通常应该继续收口成 enum 或 struct，而不是永久停在 `Value`。

### 2. 去掉“平行字符串字段”通常会减少很多隐藏分支

像 `observation_kind: String` 这种字段一开始看着方便，但时间一长就会出现：

- 字符串拼错
- 某一层忘了同步
- `kind` 和 payload 内容不一致

一旦这类信息能被类型系统表达，通常就应该尽快交给类型系统。

## 这次怎么验证

执行：

```bash
cargo fmt
cargo test
```

全部通过后，再提交这一个 feature slice。
