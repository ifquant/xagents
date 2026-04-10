# 0042 add failure-aware replanning

这次终于不是只补协议边界，而是开始让失败分支本身的行为更像一个真正的 agent runtime。

前面几步我们已经把这些中间协议收得比较稳了：

- `ExternalObservationRequest`
- `ToolFailureObservation`
- `ReviewObservation`
- `ModelFollowUpDirective`

但行为上还有一个明显短板：

- 成功后可以继续规划
- 失败后大多数时候只会落到 critic review，或者直接结束

这跟 Claude Code 风格还是有差距，因为真正有价值的地方，往往就在失败之后系统还能不能重新组织下一步。

## 这次改了什么

### 1. `ToolFailure` 分支开始支持 planner follow-up

位置：

- `crates/runtime/src/lib.rs`

现在 `CoordinatorObservation::ToolFailure` 的处理逻辑变成了：

1. 如果 profile 仍要求 critic review，并且 critic 可以生成
   继续走原来的 critic 路径

2. 如果 profile 不要求 critic
   把 `ToolFailureObservation` 序列化成 JSON-first observation
   再交给 planner/router 做一次 follow-up 判断

也就是说，失败分支第一次真正拥有了：

- observe failure
- ask planner what next
- continue execution if planner gives a next step

这才更像 agent runtime，而不是简单失败即停。

### 2. 这次故意没有改默认 critic 语义

这是一个很关键的工程取舍。

如果直接让所有 failure 都优先走 planner，现有的：

- `OnFailure`
- `Always`

这些 critic 语义会马上被打散，系统行为会一下子变很多。

所以这次的策略是：

- critic 仍然有最高优先级
- failure-aware replanning 先只在 `critic disabled` 的 profile 上启用

这让新行为可以先被验证，又不会把已有默认行为整体推翻。

## 为什么这一步比继续加 schema 更重要

因为到这里，成功链和失败链终于开始在行为上靠近了：

- success: observe -> planner -> follow-up
- failure: observe -> planner -> follow-up

虽然 failure 目前还只在一部分 profile 条件下启用，但这是从“只有 happy path 会重新规划”迈向“控制路径也能重新规划”的关键一步。

没有这一步，再多的 typed contract 也还是偏静态；  
有了这一步，runtime 才开始真正利用这些协议做行为决策。

## 一个重要的产品判断

为什么先做 “critic disabled 时的 failure-aware replanning”，而不是直接把默认 profile 也改掉？

因为这里其实有两层问题：

1. 系统有没有能力在失败后继续规划
2. 默认产品策略到底应该优先 planner 还是优先 critic

这次只解决第 1 层，先证明能力成立。  
第 2 层属于产品策略，不适合和能力落地绑在一个提交里一起改。

这也是这一步比较稳的地方。

## 两个容易忽略的工程点

### 1. 失败重规划最好先挂在已有 observation contract 上

这次不是重新发明一套 failure prompt，而是直接复用：

- `ToolFailureObservation`

这样 planner 入口没有出现第二套失败协议，后续才不会裂成两条路。

### 2. 行为演进最好尊重现有 policy

如果 profile 已经明确要求：

- `CriticReviewMode::OnFailure`
- `CriticReviewMode::Always`

那 runtime 就不应该偷偷把它绕过去。

所以这次 failure-aware replanning 是 policy-aware 的，而不是无条件劫持失败分支。

## 验证

补了一条关键测试：

- 当 `critic` 关闭时，`tool failure` 可以触发 follow-up replanning，并执行恢复动作

同时确认原有：

- critic failure review
- success replanning
- model follow-up

都没有回归。

最后运行：

```bash
cargo fmt
cargo test
```

全部通过。
