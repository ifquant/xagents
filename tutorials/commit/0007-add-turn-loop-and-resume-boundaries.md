# 0007: 为 runtime 补 turn loop 与 resume 边界

## 背景

前一版 runtime 已经能跑通 `Coordinator -> Worker -> Tool -> Merge -> Session Persist` 的最小闭环，但它更像“一次任务只走一段线性流程”。这和 Claude Code 风格系统还有一个明显差距：真正的执行链路应该按 turn 推进，而不是把整个任务压成一个单次工具调用。

这次提交先不做完整 planner，也不做复杂 compact，而是先把 turn 边界补出来，让 runtime 至少具备：

- 每一轮执行都有显式事件
- session snapshot 能记录已经完成了多少轮
- resume 时可以看到会话推进到了哪里
- 后续再加 compact / summarize 时有稳定插点

## 主要目标

这次改动的目标只有三个：

1. 把 `start_task` 改成显式 turn loop，而不是单次直线执行
2. 让 turn 边界进入事件流和 snapshot
3. 先补一个最小 follow-up hook，证明 runtime 已经可以从“一个 turn”推进到“下一个 turn”

## 改动概览

这次提交主要做了这些事情：

- 在 `core` 里新增 `TurnStarted` 和 `TurnCompleted` 事件
- 在 `SessionSnapshot` 中新增 `turns_completed`
- 在 `runtime` 中引入 turn queue，让 worker / critic 都按 turn 执行
- 加入第一个 follow-up hook：`search:...` 成功后，自动读取第一个命中的文件
- 在 CLI 的 `resume` 输出中增加 `turns_completed`
- 补测试，覆盖 turn loop、timeout、resume 边界

## 关键知识

### 1. 为什么 turn 边界要进事件流

如果只有“任务开始”和“工具完成”，那恢复时只能知道任务大概做过什么，但很难知道系统是按哪一轮推进的。把 `TurnStarted` / `TurnCompleted` 也写进 event log 后，会话就不再只是工具流水，而是变成可回放的执行时间线。

### 2. 为什么 snapshot 要记 `turns_completed`

snapshot 的职责不是复述所有细节，而是提供一个“恢复锚点”。`turns_completed` 看起来简单，但它解决了一个很实际的问题：当你恢复会话时，可以先确认 runtime 已经完成了多少轮，而不是只看到最终状态字段。

### 3. 为什么先做最小 follow-up hook

如果 turn loop 只支持“一轮结束就退出”，那它只是换了个写法，并没有证明 runtime 真能跨轮推进。这里选 `search -> read first hit` 作为第一条 follow-up 链路，是因为它简单、可测试，而且能明确说明：

- 第一轮先用 search 找候选
- 第二轮再用 filesystem 读取结果
- 两轮都落进同一条 session 事件流

## 补充知识

Rust 里做这类 runtime 时，一个常见错误是过早把 planner、调度器、长会话压缩全部揉在一起。更稳的做法通常是：

- 先把事件协议和状态边界钉死
- 再把 loop 和恢复点做好
- 最后才往里面填更复杂的决策逻辑

原因很直接：如果边界没稳，后面不管加多少 planner 或 brain adapter，都会因为状态不可回放而越来越难维护。

## 验证

本次提交用这些方式验证：

```bash
cargo test
cargo run -p xagents-cli -- run --profile coding-default "shell:false"
cargo run -p xagents-cli -- --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles run --profile coding-default "search:needle:."
```

其中第三条命令适合在仓库外的临时目录执行，因为 `profiles/` 默认是相对当前工作目录解析的。

## 未覆盖项

这次没有实现这些内容：

- planner-driven 的任意多轮生成
- compact / summarize 真正逻辑
- token / cost accounting
- 真正的 model brain adapter
- 更复杂的 Claude Code 风格交互壳
