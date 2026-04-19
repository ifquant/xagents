## 背景

上一轮已经把 `queue_update_action` 从 `decision.payload` 提升成了 `PlanningArtifact` 顶层协议字段，但 planner 还有一批控制语义仍然散在 payload 里，例如：

- `kind`
- `frontloaded`
- `follow_up_goal`
- `delegation_kind`
- `confirmation_source`
- `status_answer_count`

这些字段本质上都不是“随便塞一点调试信息”，而是在表达 planner 对一条控制路径的判断。继续把它们留在 `payload` 里，会让：

- runtime / tests / trace 继续依赖字符串约定
- 新旧协议混跑时更难分清哪些字段是正式语义，哪些只是兼容残留

## 主要目标

把这批控制语义正式收口成强类型协议，让 planner 输出的“控制意图”不再主要靠 payload 字符串表达。

这次采用的落点是：

- `PlanDecision.control: Option<PlanControlMetadata>`

而不是继续往 `payload` 里加更多 `kind=...` 之类的键。

## 改动概览

### 1. 在 `core` 里新增 typed control metadata

文件：

- `crates/core/src/lib.rs`

新增了：

- `PlanControlKind`
- `PlanControlMetadata`
- `PlanDecision.control`

`PlanControlMetadata` 现在覆盖这些正式字段：

- `kind`
- `frontloaded`
- `follow_up_goal`
- `delegation_result_kind`
- `confirmation_source`
- `status_answer_count`

而且都带了 `serde(default)` 兼容策略，所以旧事件和旧 JSON 仍然能安全反序列化。

### 2. built-in planner 直接填写 typed control

文件：

- `crates/brains/src/lib.rs`

planner 现在在这些路径上直接写 `decision.control`：

- `resumed status follow-up`
- `resumed weak confirmation follow-up`
- `frontloaded follow-up`
- `delegation step`
- `delegation merge directive`
- `delegation result merge`
- 普通 `control follow-up`
- `external-result-follow-up`
- `explicit-follow-up`

也就是说，planner 现在不会只写：

```json
{ "kind": "resumed-history-confirmation-follow-up" }
```

而是会写一份强类型 `PlanControlMetadata`，payload 里的老字段只保留兼容和过渡价值。

### 3. trace detail 开始显示 typed control

文件：

- `crates/session/src/lib.rs`

`PlannerDecisionRecorded` 的 node summary 现在会直接显示：

- `control=<PlanControlKind>`
- `frontloaded=<bool>`

这样 replay 看一条 planning trace 时，不需要再回头翻 `payload.kind`。

### 4. 测试从 payload 断言切到 typed metadata

文件：

- `crates/brains/src/lib.rs`
- `crates/session/src/lib.rs`
- `crates/runtime/src/lib.rs`
- `crates/core/src/lib.rs`

这次把关键断言从：

- `decision.payload.get("kind")`
- `decision.payload.get("frontloaded")`

切成了：

- `decision.control.kind`
- `decision.control.frontloaded`
- `decision.control.confirmation_source`
- `decision.control.status_answer_count`

这样测试面和正式协议面终于对齐了，不再是“代码走新字段，测试还盯着旧 payload”。

## 关键知识

### 为什么这次把字段放在 `PlanDecision`，而不是继续只放 `PlanningArtifact`

因为这批控制语义并不只存在于 queue-aware artifact。

有些 planner 输出仍然只是一个单步 `PlanDecision`，例如：

- `resumed-status-follow-up`
- `explicit-follow-up`
- 普通 `external-result-follow-up`

如果只把控制元数据放进 `PlanningArtifact`，这些没有 artifact 的路径就还得继续靠 payload。  
所以这一步的正确边界是：

- queue 更新动作：属于 `PlanningArtifact`
- 控制路径语义：属于 `PlanDecision`

这是两层不同的协议责任。

### 为什么这类字段不能一直靠字符串 `kind`

字符串 `kind` 的问题不是“难看”，而是它让协议边界一直处于半显式状态：

- 调用方不知道哪些字符串是正式支持的
- 重构时编译器帮不了你
- trace / runtime / tests 很容易各自记一套字符串常量

而 `enum + struct` 的好处是：

- 新增一种控制路径时，编译器会逼你补齐所有匹配点
- trace、runtime、tests 可以共享同一个类型系统
- 旧 payload 可以留作兼容，但不会再是主协议

## 补充知识

### 补充 1：协议升级时，优先把“控制意图”从 debug payload 里抽出来

很多系统在早期都会把控制意图先塞进 JSON payload，因为这样改得快。  
但一旦这个字段开始被：

- runtime 真正消费
- trace 真正展示
- tests 真正断言

它就已经不是调试字段了，而是协议。  
这时候继续假装它只是 payload，会让系统长期停留在“看起来 typed，实际上靠字符串”的状态。

### 补充 2：先让编译器报出所有构造点，是做协议升级最稳的方法

这次给 `PlanDecision` 增加 `control` 后，第一轮 `cargo test --no-run` 直接把：

- `brains`
- `runtime`
- `session`

里所有漏掉的 `PlanDecision { ... }` 构造点都报了出来。  
这是协议改造里非常高效的工作流：

1. 先把类型定义改对
2. 再让编译器列出所有未补齐位置
3. 最后把测试断言一起切到新字段

这样比先手工搜 payload、再猜哪些地方重要稳得多。

## 验证

这次跑过：

```bash
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test -p xagents-core --lib
cargo fmt
cargo test
```

## 未覆盖项

这次没有继续做：

- 删除所有旧 `payload.kind` / `payload.frontloaded` 兼容字段
- 给 `PlanControlKind` 增加独立 query/filter 维度
- 把 trace aggregate 再按 `PlanControlKind` 做 cross-session 统计

这一步只解决一个明确问题：planner 的控制语义已经进入 typed 协议，不再主要靠 `decision.payload` 里的字符串解释。
