# 0448: explicit session start collision guard

这次补的是显式 session identity 公开之后最危险的一个边界：重复 `start` 同一个 `session_id`。

## 问题是什么

上一轮我们做了：

- runtime `start_task_with_session_id(...)`
- CLI `run --session-id`

这让首轮 session identity 终于可以被外部提前持有。但也顺手暴露了一个新风险：

- 如果同一个 `session_id` 已经存在持久化历史
- 或者这个 `session_id` 当前正处于 live 运行中
- 再次 `start_task_with_session_id(...)` 之前是不会被拒绝的

这不是“行为有点奇怪”那么简单，而是真的可能污染状态：

- event log 会继续往同一个 `events/<session>.jsonl` 追加
- snapshot / compaction 文件会按各自 run 的局部 seq 去写
- `resume(...)` 最后会把这两条 run 混成同一个 session 来读

## 这次怎么修

在 `crates/runtime/src/lib.rs` 里新增了一个启动前 admission fence：

- 如果 `session_id` 已经在 live registry 里，拒绝 start
- 如果 `session_id` 已经有 persisted events / snapshot / compaction，拒绝 start

也就是说：

- `start_task_with_session_id(...)` 只允许用于“全新 session”
- 已有 session 的唯一复用方式仍然是 `continue_session(...)`

这条规则很重要，因为它把“显式 identity”保持在可控范围内，而不是把它变成“任意重入同名 session”的捷径。

## 为什么这次不做更重的锁

理论上，还可以继续做：

- store 层锁
- 跨进程锁
- attach / reconnect 协议

但这不是这一步该承担的复杂度。

当前最小正确修复，就是先在 runtime admission 边界上把重复 start 挡掉。这样能立刻封住最危险的持久化污染路径，而且不会把实现拖进更重的分布式/多进程协调问题。

## 测试补了什么

这次补了两类 runtime 回归测试：

1. 已有 persisted session，再次 `start_task_with_session_id(...)` 会失败
2. 同一个 `session_id` 正在 live 运行时，第二次 start 会失败

第二个测试尤其关键，因为它验证的不是“最终 snapshot 是否冲突”，而是 runtime 会在 admission 阶段就拒绝第二个 run，不让它开始写状态。

## 现在的边界更清楚了

到这一步，显式 session identity 的语义已经比较干净：

- `allocate_session_id()` / `run --session-id` 用于提前持有首轮 identity
- `start_task_with_session_id(...)` 只负责启动一个全新的 session
- `continue_session(...)` 才是复用已有 session 的正规入口

这为后面的 public live handle / attach-reconnect 继续铺路，但不会先把状态面搞脏。
