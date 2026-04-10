# 0043 add review observation replanning fallback

这次继续沿着控制路径补对称，但重点不是“再加一个协议”，而是把 `ReviewObservation` 真正变成有行为意义的输入。

上一提交做完之后，系统已经有了：

- `ToolFailureObservation`
- failure-aware replanning

但 review 分支还有一个明显缺口：

- runtime 已经能生成 `ReviewObservation`
- planner 也已经能识别它
- 可一旦 `critic` 因为 child budget / depth 约束不能生成
- review observation 还是会被直接丢掉

这意味着 review 分支在“类型上存在”，但在某些关键路径上“行为上并不存在”。

## 这次改了什么

### 1. `ReviewRequest` 分支加了 planner fallback

位置：

- `crates/runtime/src/lib.rs`

现在逻辑是：

1. 如果 `critic` 可以生成
   继续走原来的 critic 路径

2. 如果 `critic` 不能生成
   把 `ReviewObservation` 序列化成 JSON-first 输入
   再交给 planner/router 做 follow-up

这让 review 分支终于和 failure 分支一样，也有：

- observe review condition
- ask planner what next
- continue if planner gives a next step

### 2. 成功路径里，`ReviewObservation` 现在按 policy 一定会先被创建

这一步很重要。

之前即使 profile 设了：

- `CriticReviewMode::Always`

如果 `critic` 不能 spawn，runtime 甚至不会先创建 `ReviewRequest`。  
它会直接绕回普通成功路径，等于把“必须 review”的 policy 静默吃掉。

现在改成：

- 只要 policy 是 `Always`
- 就先创建 `ReviewObservation`
- 后面再由 `ReviewRequest` 分支决定：
  - 走 critic
  - 或走 planner fallback

这让 policy 和执行资源约束终于被正确拆开了。

## 为什么这个改动很关键

因为这里其实有两个维度，之前是混在一起的：

1. 产品策略：这个 turn 是否应该被 review
2. 资源现实：当前能不能真的 spawn 出 critic

如果把这两件事混成一个判断，就会出现之前那种问题：

- 因为 spawn 不出来
- 系统就假装根本不需要 review

这在 agent runtime 里是很危险的，因为它会让 policy quietly degrade，而且很难被察觉。

这次做完之后，策略和资源被分开了：

- 策略先决定要不要产生 `ReviewObservation`
- 资源再决定 review 后续由谁处理

这是一个更成熟的 runtime 处理方式。

## 这一步和 Claude Code 对齐在哪里

Claude Code 风格真正像 agent 的地方，不是“永远成功”，而是：

- 遇到控制条件
- 还能继续组织下一步
- 并且不会因为某个子角色暂时不可用，就把策略直接吞掉

这次就是把 review 分支往这个方向推了一步。

它还不是完整的 review planner，但已经从：

- “有 critic 就 review，没 critic 就算了”

变成了：

- “先生成 review condition，再决定由 critic 还是 planner 继续处理”

这明显更接近一个稳定的协调器。

## 两个容易忽略的工程点

### 1. `Always` policy 不应该依赖 spawn 成功才成立

`Always` 的意思应该是：

- 语义上总要进入 review path

而不是：

- 只有 spawn 成功时才算 `Always`

这次修的其实就是这个语义漏洞。

### 2. fallback 最好复用已有 observation contract

这次没有再发明新的 review fallback prompt，而是直接复用：

- `ReviewObservation`

所以 review 主路径和 fallback 路径仍然共享同一个中间协议，这样系统不会在 review 这块再裂成两套语义。

## 验证

补了一条关键测试：

- 当 `CriticReviewMode::Always` 打开，但 `max_children_per_task` 限制导致 critic 不能 spawn 时
- runtime 会把 `ReviewObservation` 回交 planner
- 然后继续执行 follow-up worker turn

并确认原有：

- critic 正常 review
- failure-aware replanning
- success replanning

都没有回归。

最后运行：

```bash
cargo fmt
cargo test
```

全部通过。
