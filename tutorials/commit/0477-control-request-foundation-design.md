# 0477: 为什么要先写 Control Request Foundation 设计稿

## 背景

`xagents` 最近已经连续补了很多 session control 相关能力：

- pending approval `request_id`
- approve / deny
- session cancel
- live interrupt
- same-process reconnect claim
- claim-aware interrupt
- 多套 inspection surface

如果只看这些提交，会很容易产生一种错觉：好像只要继续沿着 runtime 小 patch 往前补，就会自然长出完整 control plane。  
但这条路有一个明显风险：每一块都“已经能用”，却还没有统一的 request lifecycle 模型。

## 主要目标

这次新增的不是实现代码，而是一份给 `Phase 34: Control Request Foundation` 使用的设计稿：

- `notes/claude-code-best-control-request-foundation.md`

它的作用不是讲抽象概念，而是把当前真实代码里已经存在的几种 control surface 统一映射起来：

- pending tool approval request_id
- approve / deny 流程
- session cancel
- same-process reconnect claim / interrupt ownership
- 当前 inspection surface

## 改动概览

这次新增两份文档：

- `notes/claude-code-best-control-request-foundation.md`
- `tutorials/commit/0477-control-request-foundation-design.md`

其中设计稿明确拆开了五层：

1. request identity
2. request state machine
3. request resolution summary
4. transport-neutral runtime contract
5. transport-specific future work

这五层拆开之后，后面的 coding subagent 就不会再把 `request_id`、`generation`、`claim_id`、cancelled snapshot、remote websocket envelope 混成一团。

## 关键知识

这一轮最重要的认识是：  
当前 `xagents` 其实已经有一个“半成型 control request”，那就是 pending approval。

它已经具备：

- request identity：`PendingToolApproval.request_id`
- waiting state：`ExecutionState::WaitingForApproval`
- resolution：approve / deny / cancelled overlap
- persistence：snapshot + replay

所以 Phase 34 不是从零开始发明 control request，而是把 pending approval 从“特例 handle”提升成通用骨架，再把 cancel / interrupt / inspection 一起投影进去。

另一个关键点是：same-process reconnect claim 不能被误当成 request identity。

- `claim_id` 回答的是“谁有权中断”
- `request_id` 回答的是“这是哪个控制请求”

这两个问题如果混在一起，后面做 runtime contract 或 remote transport 时一定会乱。

## 补充知识

设计稿里专门限制了 `claude-code-best` 的使用方式：  
只拿它来澄清 control-request lifecycle 的形状，不拿它来反向主导 `xagents` 现在就做 websocket/bridge。

这是因为 `claude-code-best` 已经有：

- `control_request`
- `control_response`
- `control_cancel_request`

这种 envelope 很值得参考，但 `xagents` 当前的实际基础还在本地 runtime/session。  
如果先做 transport 外壳，再回头补 runtime contract，就会把协议字段变成主导，结果反而更容易失真。

## 这份设计稿该怎么用

后续 coding subagent 应该把这份文档当成 `Phase 34` 的实现边界说明，而不是普通背景阅读材料。

使用方式应该是：

1. 先按文档里的五层拆分新类型和新 API。
2. 优先把 pending approval 映射成第一种 `ControlRequestRecord`。
3. 保留现有 approve / deny / cancel / interrupt API，不做大范围替换。
4. 只补 runtime/session 的 typed lifecycle，不提前进入 websocket/bridge。

如果后续实现方案违背了这几个点，比如：

- 把 `claim_id` 当成 request id
- 直接把 `ExecutionState` 当成 request state machine
- 先做 remote protocol 再补 runtime contract

那就应该回到这份设计稿重新校正。

## 验证

这次只新增 Markdown 文档，按最低成本验证即可：

```bash
git -C /Users/dev/workspace2/agents_research/xagents diff --check
```

## 未覆盖项

- 这次没有修改 `crates/core`
- 这次没有修改 `crates/runtime`
- 这次没有修改 `crates/session`
- 这次没有修改 `notes/claude-code-best-mainline-plan.md`
- 这次没有实现 websocket / bridge / remote session manager
