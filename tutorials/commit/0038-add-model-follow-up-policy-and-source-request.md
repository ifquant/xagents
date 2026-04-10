# 0038 add model follow-up policy and source request

这次把 runtime 往 Claude Code 风格又收紧了一步，但重点不是“让它多跑几轮”，而是先把“为什么该继续、为什么该停止”讲清楚。

提交前的状态是：

- `tool / knowledge / action` 成功后已经能触发 follow-up planning
- 默认 planner 也已经能理解 `continue after ... result`
- 但是 worker 回合里还没有把“上层请求”和“下层执行 prompt”分开
- `model` 成功回合也没有正式的继续/停止 contract

这会导致两个问题：

1. coordinator 回看结果时，经常只能看到 `knowledge:...`、`shell:...` 这种低层执行指令，而看不到最初的用户意图
2. 一旦允许 `model` 也参与 follow-up，如果没有边界，就很容易进入 placeholder 自旋

## 这次改了什么

主要改动在 `crates/runtime/src/lib.rs`。

### 1. 给 worker turn 增加 `source_request`

现在 `PlannedTurn::Worker` 不只保存：

- `prompt`

还会保存：

- `source_request`

两者的职责分开：

- `prompt`：当前这个 worker 真正要执行的内容
- `source_request`：这个执行回合对外应该归属到哪个请求语义

具体策略是：

- 初始输入 / resume 输入进入 worker 时，`source_request` 取上层用户请求
- follow-up 重新规划出来的新 worker turn，`source_request` 改成它自己的执行 prompt

这样第一次 follow-up 还能保留原始意图，第二次开始又不会无限把同一个原始请求带下去。

### 2. coordinator 观察结果时，改用 `source_request`

以前 worker 成功或失败后，往 coordinator 回传的是当前 `worker_prompt`。

现在改成回传 `worker_source_request`。

这意味着：

- `look up workspace layout`
  首先被 planner 改写成 `knowledge:workspace layout`
- knowledge 成功后，coordinator 看到的原始请求仍然是 `look up workspace layout`
- 所以 follow-up planner 有机会继续做高层判断，而不是被 `knowledge:` 这个显式前缀直接短路

这一步很关键，因为 Claude Code 风格不是“死盯执行指令”，而是持续围绕原始任务推进。

### 3. 给 `model` 成功回合加正式的 follow-up policy

新增了一个保守分支：`CoordinatorObservation::ModelFollowUp`。

规则不是“model 一成功就继续”，而是：

- 普通 model 回合：默认直接收束
- 只有当它处理的是 `continue after ... result` 这种外部结果 follow-up
- 且输出里显式包含：
  - `next: ...`
  - 或 `continue with: ...`

runtime 才会把它解释成下一步 worker 指令，再继续执行。

这相当于先定义了一个最小 observation contract：

```text
observed ...
next: shell:...
```

后面接真模型时，可以把这个 contract 升级成结构化 schema，但这一步先保证闭环是稳定的。

## 为什么这次不是继续扩 analytics

因为这里才是更贴近 Claude Code 的主线：

- planner 先决定怎么做
- worker 执行外部动作
- coordinator 观察结果
- model 只在需要时给出下一步
- 没有明确下一步就停

而不是一直往 `trace query`、`bucket`、`comparison` 那条分析面继续扩。

## 两个新手容易忽略的点

### 1. “原始请求” 和 “当前执行指令” 不是一回事

很多多阶段 runtime 一开始都会把它们混在一起。

但一旦你要做：

- replanning
- tool loop
- resume
- audit

这两个概念迟早要拆开。  
不拆，planner 很快就只能看到低层 prompt，系统会越来越像“脚本调度器”，不像 agent runtime。

### 2. 停止条件最好先保守，再放开

很多循环系统的问题不是“不会继续”，而是“太会继续”。

在 placeholder 阶段尤其如此：

- 先要求显式 `next:`
- 再决定要不要放宽成更自然语言的 continuation

这比一开始就让 model 自动猜下一步安全得多，也更容易测试。

## 验证

我补了几类测试，核心看两件事：

- 没有 directive 时，`model` follow-up 会自然停止
- 有显式 directive 时，`model` 可以把外部结果继续推进成下一次 worker 执行

并且同步修正了原有测试预期，因为：

- `look up ...` 不再把 knowledge 结果直接当最终输出
- `repeat last output` 也会进入一次 follow-up model synthesis

最后运行：

```bash
cargo fmt
cargo test
```

全部通过。
