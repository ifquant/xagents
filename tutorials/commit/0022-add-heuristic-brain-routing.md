# 0022 add heuristic brain routing

## 这次改了什么

这次把 coordinator/planner 也接到了 `knowledge` 和 `action` 路径上。

之前 runtime 已经“能执行”：

- `knowledge:<query>`
- `action:<name>:<json>`

但 planner 还“不太会用”，只有用户显式写出前缀才会触发。

现在 heuristic planner 已经能把一部分自然语言请求改写成显式 brain path：

- `look up ...`
- `research ...`
- `recall ...`
- `run action ...`
- `invoke action ...`
- `trigger action ...`

## 为什么这一步重要

如果系统只有执行能力，没有规划能力，那么这些能力仍然只是“藏在 runtime 里的接口”，不是 coordinator 真正会调度的能力。

Claude Code 风格系统的关键不只是 executor 能跑，还在于 planner/coordinator 知道什么时候该走哪条路径。

所以这一步的意义是把：

- “可以调用”

推进成：

- “开始会规划调用”

## 这次怎么做的

没有直接上复杂 planner，而是继续沿用现在的 heuristic router，把规则扩展到 knowledge/action：

```text
look up workspace layout -> knowledge:workspace layout
run action plan_step -> action:plan_step:{}
```

另外，初始任务现在也会先经过同一层 heuristic router，而不是只在 resume 场景才会尝试改写。

这让 planner 行为更一致：

- 初始输入可规划
- resume 输入也可规划

## 为什么先做 heuristic，而不是立刻上 model-backed planner

因为当前更缺的是边界，而不是“更聪明”的模型判断。

如果 planner 还没把三类路径的职责钉稳，就直接接真实模型，很容易把：

- tool planning
- knowledge planning
- action planning

重新揉回一坨模糊的 prompt 逻辑里。

先用规则把路径打通，后面再换成 model-backed planner，风险更低。

## 这次怎么验证

执行：

```bash
cargo test
```

重点覆盖：

- 初始自然语言 `look up ...` 能路由到 `knowledge:...`
- resume 自然语言 `run action ...` 能路由到 `action:...:{}`
- 既有 search/fs/model 路径不回归

## 没做什么

这次没有做这些事：

- 没让 planner 根据 profile 动态选择更复杂的 route 策略
- 没让 coordinator 在 knowledge 结果后自动接续下一步 model 推理
- 没做真实 model-backed planner
- 没新增 brain 专属事件协议

## 补充知识

在 agent 系统里，“执行器支持某能力”和“planner 会稳定使用某能力”是两回事。

很多项目会误以为前者完成了就等于后者也完成了，结果上线后发现新能力几乎永远不会被调到。更稳的方法，是先显式补 planner 路由，再谈更智能的自动化决策。
