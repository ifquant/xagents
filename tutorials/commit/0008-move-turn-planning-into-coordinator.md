# 0008: 把 turn planning 收回 coordinator

## 背景

上一版 runtime 已经有 turn loop，但“下一轮该做什么”还写在 worker 执行后的 hook 里。这样虽然能跑通 `search -> read`，但责任边界并不清楚：执行者一边跑工具，一边又替协调者决定下一步，这和 Claude Code 风格系统不够对齐。

更稳的做法是把“观察结果”和“规划下一步”拆开：

- worker 负责执行
- coordinator 负责决定下一轮
- critic 是否介入，也尽量由 coordinator 统一判断

## 主要目标

这次提交主要解决三个问题：

1. 让 runtime 明确出现 `coordinator -> worker -> coordinator` 的规划闭环
2. 把 planning 决策写进事件流，而不是藏在运行时代码分支里
3. 让后续 compact、planner、model-driven orchestration 有稳定插点

## 改动概览

本次改动包括：

- 在 `ExecutionEvent` 中新增 `CoordinatorPlanned`
- 在 `runtime` 中引入 `CoordinatorTurn`、`CoordinatorObservation`、`CoordinatorDecision`
- 初始任务先进入 coordinator turn，再由 coordinator 派发 worker
- worker 成功后，不再直接硬编码 follow-up，而是把结果交回 coordinator 再决定
- 失败后的 critic 介入，也改为通过 coordinator planning 触发
- 测试更新为新的 turn 数边界，并校验 `CoordinatorPlanned` 事件存在

## 关键知识

### 1. 为什么执行和规划要分开

如果 worker 一边执行工具，一边决定下一个工具，那系统会越来越像“脚本拼接器”。一旦以后要加入：

- model planner
- budget-aware routing
- compact 后重规划
- domain-specific policy

这些逻辑都会被塞进 executor 附近，边界会很快变脏。把规划收回 coordinator 后，worker 的职责就更单纯，后面扩 planner 时也更自然。

### 2. 为什么 planning 也要变成事件

很多系统只记录“工具调用了什么”，却不记录“为什么走到下一步”。这会导致 resume 和调试时只能看见结果，看不见决策。`CoordinatorPlanned` 的价值就在这里：你不仅能知道系统做了什么，还能知道 coordinator 当时是基于什么原因派出下一轮。

### 3. 为什么先做规则驱动，而不是立刻上模型规划

现在的 planning 规则仍然很小，例如：

- 初始输入先交给 worker
- `search` 成功后读取第一条命中
- 失败后按 policy 决定是否引入 critic

这不是最终形态，但它已经把“planner 的位置”固定下来了。先钉住位置，再把规则换成模型或更复杂策略，风险会低很多。

## 补充知识

做 runtime 演进时，一个常见误区是“既然下一步逻辑很简单，就先写在当前分支里”。短期看很快，长期看会让系统失去层次。一个实用判断标准是：

- 如果逻辑是在决定“接下来该由谁做什么”，那它更像 orchestration
- 如果逻辑是在真正执行某个已决定的动作，那它更像 execution

这个判断标准很适合在 agent runtime 里持续用来切边界。

## 验证

本次提交用这些命令验证：

```bash
cargo test
cargo run -p xagents-cli -- run --profile coding-default "shell:false"
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles run --profile coding-default "search:needle:."
```

第三条命令需要在带有临时样本文件的目录里执行，才能验证 `search -> coordinator planning -> read` 这条多轮链路。

## 未覆盖项

这次仍然没有做这些内容：

- model-driven planner
- compact / summarize 真正逻辑
- richer memory / replay policy
- 任意深度的子 agent 编排
- 更复杂的 Claude Code 风格交互壳
