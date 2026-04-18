# 0083: 给 direct resume 增加显式的 `QueueUpdateAction::Resume`

这次提交继续沿着 Claude Code 风格的 continuation 主线收口，但重点不是新的 planner 规则，而是把 queue continuation 的协议语义做得更诚实。

一句话说：

- 之前：direct resume unfinished queue 会重新写一条 `TaskQueueRecorded`，但 `queue_update_action` 还是 `Replace`
- 现在：direct resume 会显式写成 `QueueUpdateAction::Resume`

也就是：

- “继续旧 queue”
  不再伪装成
- “新 queue 替换旧 queue”

## 为什么要做

上一轮我们已经修了一个更大的行为问题：

- 如果 unfinished queue 原本来自 `preplanned` control-path continuation
- resumed continuation 也会继续保持 `preplanned=true`

但协议层还有一个明显歧义：

- queue provenance 已经知道这是从旧 queue 继续
- trace 里也知道这是 resumed continuation
- 可 `TaskQueueRecorded.queue_update_action` 仍然是 `Replace`

这会带来两个问题：

### 1. replay / trace 语义不够干净

看到 `Replace` 时，读者很容易理解成：

- planner 又新生成了一条 queue，把旧 queue 替掉了

但 direct resume 的事实不是这样。

它真正做的是：

- 把之前已经持久化过的 unfinished queue 接着跑下去

### 2. session memory 的 `last_queue_update_action` 会失真

如果 direct resume 永远写 `Replace`，那 resumed memory 里看到的就是：

- 最后一次 queue 更新动作是 `Replace`

但这其实混淆了两件完全不同的事情：

- 新 planning 产出了一条 queue
- session 从旧 queue 恢复并继续

所以这次需要补一个正式动作，而不是继续在文案里解释。

## 这次改了什么

### 1. `QueueUpdateAction` 新增 `Resume`

文件：

- `crates/core/src/lib.rs`

这次给核心协议加了第四种 queue 更新动作：

- `Resume`

现在 queue update action 一共四种：

- `Append`
- `Resume`
- `Replace`
- `Stop`

这一步的意义是：resume continuation 从今天开始有正式协议名词，而不是继续借用 `Replace`。

### 2. direct resume unfinished queue 改成写 `Resume`

文件：

- `crates/runtime/src/lib.rs`

在 `CoordinatorObservation::ResumedInput` 命中 direct resume 路径时，这次把：

- `queue_update_action: Some(QueueUpdateAction::Replace)`

改成了：

- `queue_update_action: Some(QueueUpdateAction::Resume)`

这样 resumed continuation 进入事件流时，语义就对了。

### 3. runtime 把 `Resume` 当作“恢复当前 queue”而不是“追加”

文件：

- `crates/runtime/src/lib.rs`

`apply_queue_update(...)` 和 `session_memory_packet(...)` 都同步学会了：

- `Resume`

它们的行为和 `Replace` 很接近：

- 都是把当前 active queue 视为“当前应该继续的那条 queue”

但语义不同：

- `Replace`: 新 queue 取代旧 queue
- `Resume`: 从持久化 memory 恢复并继续旧 queue

这种“行为相近、语义不同”的拆分很常见，因为 trace/replay/审计要看的往往不只是效果，还要看意图。

### 4. payload 解析和 provider 字符串映射同步支持 `Resume`

文件：

- `crates/runtime/src/lib.rs`
- `crates/brains/src/lib.rs`

这次顺手把 action 字符串映射也补齐了：

- `Resume` 现在能进入 payload 解析
- `brains` 侧的 action 名字映射也知道它

这样后面如果 queue continuation contract 继续扩大，`Resume` 不会是个只存在于 runtime 内部的孤立枚举值。

## 这次新增和修改了什么测试

主要是把 direct resume 的语义断言补齐。

### 1. 普通 unfinished queue direct resume 现在必须写 `Resume`

文件：

- `crates/runtime/src/lib.rs`

已有测试：

- `continue_session_can_resume_unfinished_queue_directly`

现在额外断言：

- resumed trace 里存在 `TaskQueueRecorded { queue_update_action: Resume }`
- 同时这个 resumed continuation 仍然保持 `preplanned=false`

也就是：

- 是 direct resume
- 但不是 prepared continuation

这两层语义现在都被测试固定住了。

### 2. preplanned continuation direct resume 也必须写 `Resume`

文件：

- `crates/runtime/src/lib.rs`

已有测试：

- `continue_session_marks_resumed_preplanned_queue_as_preplanned`

现在额外断言：

- resumed trace 里同样要出现 `TaskQueueRecorded { queue_update_action: Resume }`
- 同时 coordinator / planner / planned 事件仍然保持 `preplanned=true`

这说明两个维度终于被拆开了：

- queue update action 是 `Resume`
- prepared 语义是 `true`

不再只能靠一个布尔字段或者一段 reason 文案猜。

## 这次刻意没做什么

这次没有继续做：

- 新的 `Resume` 专属 trace node kind
- 基于 `Resume` 的更多 planner policy
- session trace summary 的专门统计项

原因是这一步先补协议语义，不先扩展示层。

只有 `Resume` 先成为正式动作，后面的 replay/UI/统计才值得建立在它上面。

## 验证方式

这次实际跑过：

```bash
cargo test -p xagents-runtime --lib continue_session_can_resume_unfinished_queue_directly
cargo test -p xagents-runtime --lib continue_session_marks_resumed_preplanned_queue_as_preplanned
cargo test
```

## 给新手的两个补充知识点

### 1. “行为一样”不代表“协议可以共用”

这次 `Resume` 和 `Replace` 在 runtime 内部很多地方的处理都很像：

- 都会把 active queue 变成当前继续执行的队列

但它们的意图完全不同：

- `Replace` 是新的 planning 结果
- `Resume` 是旧 planning 的续跑

系统越往后做 trace、审计、回放、质量分析，这种语义差异就越重要。

### 2. 测试控制流时，最好同时锁住“动作语义”和“来源语义”

这次 direct resume 有两个维度：

- `queue_update_action == Resume`
- `preplanned == true/false`

如果只测其中一个，会留下很大空子：

- 你可能知道它是 resumed continuation
- 但不知道它是不是 prepared continuation

或者反过来：

- 你知道它是 prepared
- 但看不出它是恢复旧 queue 还是重新 replace 一条 queue

复杂 runtime 的测试经常要这样拆维度，不然很容易“看起来差不多，其实语义已经偏了”。
