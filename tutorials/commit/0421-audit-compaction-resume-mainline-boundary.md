# 0421: 审计 compaction / resume 行为边界，确认 compact memory 已进入主线消费链

按照 `claude-code-best` 主线对齐计划，这次进入第 3 包：

- Compaction / Resume 行为边界审计

这次仍然没有改行为代码，而是把当前 compaction 到底处在什么成熟度写清楚。

## 1. 为什么 compaction 需要单独审

因为 compaction 最容易出现一种误判：

- 代码很多
- 测试很多
- 文件也有了

于是就以为它已经完全进入主线。

但从 `claude-code-best` 主线看，真正关键的不是“有没有 compaction 文件”，而是：

- compact 结果是否影响后续 runtime 行为
- compact 是否改变 resumed context
- compact 是否进入 planner prompt rebuild
- compact 是否是 query loop 的行为边界

所以这次要专门审它。

## 2. 这次看了哪些实现

这次主要看：

- `crates/core/src/lib.rs`
- `crates/runtime/src/lib.rs`
- `crates/session/src/lib.rs`

重点看：

- `CompactionHook`
- `HistoryWindowCompactionHook`
- `CompactionRequested`
- `CompactionCompleted`
- `SessionCompaction`
- `SessionMemoryPacket`
- `SessionRecord::resumed_context()`
- `ResumedContext::planner_prompt_for(...)`
- `planning_artifact_from_memory(...)`

## 3. 最重要的结论

### 结论 1：compaction 已经不是纯 persistence

这次确认，compaction 已经会影响：

- active event window
- resumed context
- planner prompt
- resumed queue restoration

所以它不是“只是落一个文件”。

### 结论 2：`memory_packet` 已经是行为输入

`SessionMemoryPacket` 当前不是只为了兼容旧 replay。

runtime 会从它读：

- status answer count
- resume provenance history
- confirmation source history
- plan control kind history
- dominant resume confirmation pattern
- dominant resume stop reason
- resumed append state
- active queue

这些都会影响后续 planning / routing。

所以 `memory_packet` 已经是主链行为输入。

### 结论 3：主要缺口在触发策略和摘要策略

当前最明显的不足不是：

- compaction 没进 planner prompt
- compaction 没被 resume 消费

这些已经有了。

真正还没成熟的是：

- compaction 主要在 `finalize_session(...)` 作为 checkpoint 触发
- 默认 hook 是 noop
- `HistoryWindowCompactionHook` 的 summary 还是启发式文本

这意味着 compaction 的消费点已经接上了，但生成/触发策略还需要主线化。

## 4. 当前 compaction 主链是怎样的

当前主链大致是：

1. session finalize
2. 调 `compaction_hook.compact(...)`
3. hook 返回 `CompactionPlan`
4. 写 `CompactionRequested`
5. 写 `SessionCompaction`
6. 写 `CompactionCompleted`
7. snapshot 记录 `last_compaction_seq`
8. 下次 resume 读 latest compaction
9. 用 `active_events_from_seq` 裁剪 active events
10. `resumed_context()` 带出 summary 和 memory packet
11. `planner_prompt_for(...)` 嵌入 memory packet
12. runtime 用 memory packet 构造 resumed observation
13. 如有 unfinished queue，runtime 可直接恢复成 `QueueUpdateAction::Resume`

这已经是一条真实行为链，不只是文件链。

## 5. 已经对齐的部分

这次文档明确把以下内容标成已进入主线：

- compaction hook 是 runtime 扩展点
- finalize 时会调用 hook
- compact 结果会落盘成 `SessionCompaction`
- `CompactionRequested` / `CompactionCompleted` 会进事件流
- resume 会用 `active_events_from_seq`
- resumed context 会带 summary / memory packet
- planner prompt 会嵌入 memory packet
- runtime 会从 memory packet 重建 observation
- runtime 能从 memory packet 恢复 unfinished queue

这些以后不该再被当成空白。

## 6. 仍未收口的部分

这次也明确写了当前缺口：

### 1. 触发点偏 session finalize

这更像：

- 结束时 checkpoint

还不是：

- 长 session 运行中持续压缩边界

### 2. 默认 hook 是 noop

也就是说，默认 runtime 不会主动 compact。

这不是 bug，但它说明 compaction 还没有成为默认主链行为。

### 3. summary 策略仍是启发式

`HistoryWindowCompactionHook` 当前会统计：

- compacted event 数量
- retained event 数量
- older window 里 tool completions 数量
- merged messages 数量
- final output preview

这有用，但还不是模型驱动或语义驱动 summary。

### 4. `CompactionArtifactV2` 还没有真正产品化

runtime 里现在会构造它，但没有成为公开落盘 artifact 主路径。

这不是当前 blocker，但说明边界还没完全完成。

## 7. 对下一步的影响

第 3 包完成后，三包审计已经形成清楚判断：

- query loop：主循环已建立，`Resume` 仍是只读入口
- tool orchestration：工具链已基本进入事件流闭环
- compaction：消费点已进主线，触发/摘要策略仍是主要缺口

所以后续真正要进入行为实现时，最合理的第一方向不是继续补文档，也不是回到 protocol。

更合理的是：

- 收紧运行中 compaction 触发策略

也就是让 compaction 不只在 session finalize 时体现，而能成为长 session query loop 中稳定的行为边界。

## 8. 这次新增了什么

新增：

- `notes/compaction-resume-mainline-audit.md`

它明确写了：

- compaction 当前已经进入哪些行为链
- memory packet 为什么已经是行为输入
- 当前仍未收口的触发/摘要策略
- 下一轮实现应该优先补哪里

## 9. 这次没有做什么

这次没有改：

- `core`
- `runtime`
- `session`
- `protocol`
- `cli`

也没有新增 schema、CLI 输出、group-by 或 query 维度。

因为这次仍然是主线边界审计，不是行为实现。

## 10. 验证

这次验证保持最小：

```bash
cargo fmt --check
```

并静态核对了：

- runtime compaction hook / finalize 触发点
- session compaction resume / resumed context
- planner prompt memory packet 消费
- runtime 从 memory packet 恢复 active queue 的路径
