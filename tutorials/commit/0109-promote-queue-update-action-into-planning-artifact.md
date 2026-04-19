## 背景

前一轮已经让 planner 会为不同的 resumed confirmation source 产出不同的 `queue_update_action`，例如 `LowBudget` 走 `Replace`，`HistoryBased` 走 `Stop`。但那时这个动作还主要藏在 `PlanningArtifact.decision.payload` 里，runtime 需要先拿到 payload，再从 JSON 里猜这次 queue 到底该怎么更新。

这会带来两个问题：

- 执行语义被埋在弱类型 payload 里，协议边界不清楚
- `Replace` 这种“正常默认值”和“显式声明 Replace”很容易混淆，后续一旦想做兼容就会踩坑

## 主要目标

把 `queue_update_action` 从 payload 里的约定字段，提升成 `PlanningArtifact` 的正式顶层协议字段，让：

- planner 明确声明 queue 更新动作
- runtime 优先消费强类型字段
- 旧 payload 只保留为兼容路径，而不是主路径

## 改动概览

这次主要改了四个地方：

1. `crates/core/src/lib.rs`

- `PlanningArtifact` 新增顶层 `queue_update_action: Option<QueueUpdateAction>`
- 用 `Option` 而不是“带默认值的必填枚举”，避免把“旧数据缺字段”和“新数据显式 `Replace`”混成一回事

2. `crates/brains/src/lib.rs`

- built-in planner 在构造 `PlanningArtifact` 时，直接填顶层 `queue_update_action`
- `delegation merge directive`、`frontloaded control follow-up`、`resumed confirmation follow-up` 这些真正有明确 queue 语义的路径，都不再只靠 payload 传动作
- 对于某些仍需要 runtime 按上下文推导默认动作的路径，例如 structured delegation result 后的普通 model merge，planner 会显式留空顶层字段，让 runtime 按 observation kind 做默认选择

3. `crates/runtime/src/lib.rs`

- runtime 现在优先读取 `PlanningArtifact.queue_update_action`
- 只有在读旧 artifact 时，才回退解析 `decision.payload["queue_update_action"]`
- `TaskQueueRecorded` 记录的动作不再依赖 payload 反解析

4. `crates/session/src/lib.rs`

- 测试 helper 也同步切到新协议，保证 session/replay 面看到的 `PlanningArtifact` 跟 runtime 真正执行的是同一套结构

## 关键知识

### 为什么这里不能直接把字段做成“必填 + 默认 Replace”

直觉上会觉得：

- 新协议里就放 `queue_update_action: QueueUpdateAction`
- 旧 JSON 反序列化时默认 `Replace`

看起来最简单，但它会破坏一个重要区分：

- 旧 artifact 没写这个字段
- 新 artifact 明确声明 `Replace`

这两种情况在运行时语义上不完全一样。  
例如 delegation completion 的 follow-up，有时 runtime 需要根据 observation kind 推导默认动作；如果你把“缺字段”也反序列化成了 `Replace`，runtime 就再也分不出来这到底是“planner 明确要 Replace”，还是“旧数据根本没提供动作，只能让我自己推导”。

所以这里更稳的做法是：

- 顶层字段用 `Option<QueueUpdateAction>`
- 新 planner 主路径写 `Some(...)`
- 旧数据走 `None`
- runtime 在 `None` 时再进入兼容或上下文默认逻辑

### 为什么兼容逻辑应该收在 runtime 解析点，而不是留在业务决策里

如果把兼容逻辑散在各个 control-path 分支里，后面每加一个 planner route，都要重新记一遍“这里还要不要查 payload”。  
这次把它收口成：

- 主路径：读 `artifact.queue_update_action`
- 兼容路径：必要时回退读 payload

这样后面的 queue policy 只关心“动作是什么”，不用再关心“动作是从哪层 JSON 挖出来的”。

## 补充知识

### 补充 1：`Option` 往往比“看起来更完整的默认值”更安全

在做协议升级时，`Option<T>` 不只是“字段可能没有”。  
它还可以表示：

- 新旧协议混跑阶段的真实不确定性
- “调用方没说”和“调用方明确说了默认值”之间的差异

这类差异在纯内存代码里不明显，但一到 event log、session replay、跨版本恢复，就会非常关键。

### 补充 2：让编译器帮你找协议升级漏点，比手工搜索可靠

这次先给 `PlanningArtifact` 加字段，然后直接跑：

```bash
cargo test -p xagents-runtime --lib --no-run
```

编译器会把所有漏掉的 `PlanningArtifact { ... }` 初始化点都报出来。  
这种“先改类型，再让编译器逼你补齐所有构造点”的方式，通常比手工 `rg` 然后猜哪些路径真的会跑到更稳。

## 验证

这次跑过：

```bash
cargo fmt
cargo test
```

并且中途针对协议升级专门跑过：

```bash
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test -p xagents-core --lib
```

## 未覆盖项

这次没有继续做：

- 删除所有 legacy payload 兼容逻辑
- 扩 session/CLI 对 `PlanningArtifact.queue_update_action` 的独立展示
- 把其他仍依赖 `decision.payload` 的控制语义一并顶层化

这一步只解决一个明确问题：`queue_update_action` 已经进入正式 planner 协议，runtime 不再把 payload 解析当主路径。
