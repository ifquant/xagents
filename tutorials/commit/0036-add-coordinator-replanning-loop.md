# 0036 add coordinator replanning loop

## 背景

前面一段时间，仓库已经补了很多 session / trace / analysis 能力。

这些东西有价值，但它们不属于 Claude Code 风格复刻的最核心主线。真正更该优先补的是：

- coordinator
- worker
- tool / brain
- 结果回流后继续规划

也就是说，系统不能只做到：

- 规划一次
- 执行一次
- 然后结束

它还需要做到：

- 观察结果
- 再决定下一步

## 主要目标

这次只做一件事：

- 让 coordinator 在成功的 tool / brain 结果之后继续重规划下一回合

## 改动概览

主要改动在：

- `crates/runtime/src/lib.rs`
- `README.md`

新增教程：

- `tutorials/commit/0036-add-coordinator-replanning-loop.md`

现在 runtime 的主闭环更接近：

1. planner/coordinator 决定 worker 要做什么
2. worker 执行 tool 或 brain
3. 结果写回事件流
4. coordinator 读取结果摘要
5. coordinator 再决定是否安排下一回合

## 关键知识

### 为什么这一步比继续扩 trace analytics 更重要

因为 Claude Code 风格的核心不是“分析系统里发生了什么”，而是“系统本身如何持续推进任务”。

如果 runtime 还停留在单跳执行：

- planner 的价值会被压缩
- tool orchestration 会显得很笨
- 多步任务只能靠用户反复重新输入

所以这一步本质上是在补行为链路，而不是补观测面。

### 为什么当前先只对外部执行结果继续规划

这次默认把下面这些结果视为适合继续规划的观察点：

- tool success
- knowledge success
- action success

而普通 `model` 成功，先仍然视为当前回合的自然收束点。

原因很现实：

- 外部执行结果通常意味着拿到了新信息，适合继续推任务
- 纯 model 回合如果默认无条件 replan，更容易在 placeholder 阶段自旋

也就是说，这一步先把最关键的“观察外部结果后继续推进”主链补稳。

## 补充知识

agent runtime 里，一个很重要的分界是：

- 什么叫“最终答案”
- 什么叫“中间观察”

工具输出、检索结果、action 结果，很多时候更像中间观察，而不是最终答案。只要把它们过早当终点，agent 就会显得很短视。

另一个经验是：

重规划不一定意味着更复杂的 planner。很多时候，先把“结果能回流给 planner”这条链接通，行为质量就会明显上一个台阶。

## 验证

执行：

```bash
cargo fmt
cargo test
```

重点验证：

- tool success 后可以触发新的 planner decision 和 follow-up worker turn
- knowledge success 后也可以触发 follow-up worker turn
- 既有 search->read 特例、resume、tool failure 路径不回归

## 未覆盖项

这次没有做：

- model success 的多步 replan 策略
- 更细粒度的停止条件
- 真实模型驱动的 replanning prompt 优化
- Claude Code 风格更完整的恢复/压缩策略
