# 0422: 收敛 `claude-code-best` 主线计划为唯一可勾选执行文档

这次提交处理的是计划文档本身。

前几次为了把主线重新拉回 `claude-code-best`，连续写了多份审计文档：

- drift 审计
- 三包执行计划
- query / turn loop 审计
- tool orchestration 审计
- compaction / resume 审计

这些文档帮助把方向找回来了，但继续保留多份平行计划会制造新问题：

- 后续 agent 不知道该读哪一份
- 已完成和未完成状态分散
- 每次执行后无法直接打勾
- 容易又沿旧文档惯性回到 `protocol/schema` 清理线

所以这次把近期主线计划收敛成唯一文档。

## 1. 新的唯一计划文档

新增：

- `notes/claude-code-best-mainline-plan.md`

它现在是 `xagents` 对齐 `claude-code-best` 的唯一主线执行计划。

这份文档保留了前几轮审计的核心结论：

- `Run` 和 `Continue` 已经统一进入 `run_session(...)`
- `Resume` 仍是只读恢复入口
- tool orchestration 已经基本进入事件流闭环
- compaction 已经进入行为消费链
- 当前最大缺口是运行中 compaction checkpoint

## 2. 为什么要做成 checklist

用户明确要求：

- 每次执行完一个，就打勾

所以新文档直接用 checklist 组织：

- Phase 0: 主线重新对齐
- Phase 1: 运行中 Compaction Checkpoint
- Phase 2: Resume / Continue 入口模型收口
- Phase 3: Tool Orchestration 后续控制信号
- Phase 4: 被动配套层

已经完成的审计项直接标成：

```md
- [x]
```

后续要做的实现项保留为：

```md
- [ ]
```

这样下一轮 agent 不需要再猜“接下来做什么”，直接从第一个未完成项开始。

## 3. 为什么删除旧文档

这次删除了近期临时文档：

- `notes/claude-code-best-mainline-audit.md`
- `notes/claude-code-best-mainline-alignment-plan.md`
- `notes/query-turn-loop-mainline-audit.md`
- `notes/tool-orchestration-mainline-audit.md`
- `notes/compaction-resume-mainline-audit.md`

这些内容不是丢了，而是被压缩进新的唯一计划文档里。

保留它们反而会让计划源头变多，不符合“只落地一份计划文档”的目标。

## 4. 哪些文档没有删

这次保留长期参考文档：

- `notes/rust-port-plan.md`
- `notes/rust-port-architecture.md`
- `notes/claude-code-best-breakdown.md`
- `notes/openclaw-breakdown.md`

原因是它们不是近期执行 checklist，而是长期参考材料。

如果删掉它们，会丢掉：

- 初始 Rust 复刻边界
- `claude-code-best` 拆解依据
- `openclaw` 工程边界参考

所以这次只清理“相关计划/审计临时文档”，不清理长期 reference。

## 5. 新计划里固定的下一步

新计划明确写了当前下一步：

- Phase 1: 运行中 Compaction Checkpoint

具体第一批未完成项是：

- 在 `runtime` 主循环中增加受 `CompactionHook` 控制的运行中 checkpoint
- 避免重复 compact 同一事件窗口
- 保持默认 `NoopCompactionHook` 行为不变
- 复用现有 `CompactionRequested -> write_compaction -> CompactionCompleted` 语义

这让下一轮实现可以直接开始，不再回到讨论层。

## 6. 冻结规则也写进唯一文档

为了避免再次漂到 `protocol/schema`，新计划里明确冻结：

- protocol-only helper 清理
- protocol-only registry / shape / entry 重构
- 不改变 runtime 行为的 protocol-only 测试瘦身
- 只扩 query/group-by/aggregate 但不改主行为的分析面扩张

以后如果要动 `protocol/cli`，必须能指向已落地的主线行为。

## 7. 这次没有做什么

这次没有改：

- `core`
- `runtime`
- `session`
- `brains`
- `protocol`
- `cli`
- `README`

也没有开始实现运行中 compaction。

这次只是在进入行为实现前，把计划源头收敛干净。

## 8. 验证

这次是文档整理，验证保持最小：

```bash
cargo fmt --check
```

另外检查了：

- `notes/` 中近期主线计划文档已收敛
- 工作树没有误碰实现文件

## 9. 后续使用方式

后续每次继续推进时，应直接打开：

- `notes/claude-code-best-mainline-plan.md`

然后选择第一个未完成 checklist 项实现。

实现完成后必须：

- 修改 checklist 为 `[x]`
- 补一篇 `tutorials/commit/NNNN-*.md`
- 提交一个清晰主题

这样计划不会再散开。
