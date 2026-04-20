# 0149: 把 stop-aware finish artifact 的 outcome 语义也拆开

这一提交继续沿 resumed confirmation / stop-pattern 主线往前推，但重点不是再加新路由，而是把已经存在的两类 stop-aware finish artifact 做成更像“一等协议”的东西。

上一轮我们已经让显式 `wrap up` / `收尾` 请求不再绕过 planner，并且把 finish artifact 拆成了两类：

- history-based stop
- repeated continuation-preserving stop

但当时它们仍然共享同一套顶层 outcome 语义：

- `done_condition`
- `replan_reason`

这意味着如果你只看 artifact 顶层元数据，还是看不出这次 finish 到底属于哪一类 stop-aware closure。

## 这次解决的问题

之前两类 artifact 的差异主要体现在：

- follow-up goal 文案
- `resume_stop_reason`

这已经比早期强很多，但还不够彻底，因为顶层 artifact 自己仍然写着通用的话：

- `control recovery and follow-up steps completed`
- `low planner budget front-loaded a control-path follow-up`

这种文案的问题是：

- 它没有错
- 但它太宽
- 宽到 replay / memory reconstruction 如果只看 artifact 顶层，仍然需要回头再读 control metadata 或 step instruction 才能判断 stop 语义

这会让 artifact 自身的信息密度偏低。

## 这次怎么拆

现在 frontloaded stop-aware artifact 的顶层 outcome 也分开了。

### history-based stop

- `done_condition`:
  - `history-based confirmation flow acknowledged and stopped`
- `replan_reason`:
  - `history-based confirmation front-loaded a clean stop follow-up`

### repeated continuation-preserving stop

- `done_condition`:
  - `repeated continuation-preserving confirmation flow stopped without extending the queue`
- `replan_reason`:
  - `repeated continuation-preserving confirmation front-loaded a stop follow-up`

这样一来，不用下钻到 follow-up instruction，artifact 顶层自己就已经能表明：

- 是“基于历史确认的干净收尾”
- 还是“因为 continuation-preserving confirm 已经重复太多次，所以强制停止且不再延长队列”

## 为什么这一步值得单独做

如果 artifact 顶层还用统一文案，那么 stop-aware finish 虽然行为上已经分开了，但回放和后续解释仍然会带一点“半结构化”味道。

这一步的价值就在于把“行为已分化”推进成“产物自己也能把分化说清楚”。

你可以把它理解成：

- 以前：只有控制字段知道发生了什么
- 现在：artifact 顶层 outcome 自己也知道发生了什么

这对后续 trace、memory、以及更上层 policy 再消费这些 artifact 都更稳定。

## 这次不是在做什么

这次没有：

- 新增 core protocol 类型
- 新增 query/group-by 维度
- 改 stop / continue 的主路由判断

它做的是更窄的一步：

- 让已经存在的 stop-aware finish artifact 拥有更精确的顶层结果语义

## 验证

这轮核心验证先看 planner：

```bash
cargo test -p xagents-brains --lib
```

完整收口仍然是：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 一个小知识点

在这种 control-plane 系统里，`reason`、`follow_up_goal`、`done_condition`、`replan_reason` 不是一回事。

- `follow_up_goal` 更像这一步要做什么
- `done_condition` 更像什么条件算完成
- `replan_reason` 更像为什么要生成这个 artifact

如果这三层都写成同一段笼统文案，系统虽然还能跑，但后来的人会更难从产物本身读懂策略边界。
