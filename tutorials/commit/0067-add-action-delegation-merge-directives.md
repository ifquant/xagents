# 背景

上一轮已经把 `ActionResult` 的 delegation payload 保留成结构化 JSON。  
但 parent planner 看到这个结果后，还是大多只会退回到一个通用 `model merge` 回合。

这意味着系统虽然“没丢掉结构”，却还没有真正利用这些结构。  
如果 child action 明明已经知道下一步应该怎么接，parent queue 还是要重新交给 model 猜一次，闭环就不够像 Claude Code 那种可持续推进的多步执行链。

# 主要目标

这次提交做的是更强的一步：

- 让 delegated action 结果可以显式携带 `merge_directive`
- 让 planner 直接接受这个 directive，改写 parent queue
- 让 trace / replay 里也看得见这次 queue 改写来自哪条 directive

# 改动概览

## 1. 在 core 里新增 typed `DelegationMergeDirective`

改动文件：

- `crates/core/src/lib.rs`

新增：

- `DelegationMergeDirective`
  - `action`
  - `steps`
  - `summary`

同时把这个字段接进：

- `DelegationResult`
- `DelegationObservation`

这样 delegation 的 child->parent handoff 不再只有“结果内容”，还可以带“下一步怎么接”的 typed 指令。

## 2. runtime 会从 action JSON 里提取 merge directive

改动文件：

- `crates/runtime/src/lib.rs`

新增逻辑：

- `delegation_merge_directive()`
  - 仅对 `ActionResult` 生效
  - 从 action provider 返回的 JSON 里提取 `merge_directive`
- `worker_delegation_result()`
  - 除了生成 `result_payload`
  - 还会把可解析的 `merge_directive` 写进 `DelegationResult`

也就是说，action provider 现在不仅能“告诉 parent 我做完了什么”，还可以“告诉 parent 下一步跑什么”。

## 3. built-in planner 优先消费 action merge directive

改动文件：

- `crates/brains/src/lib.rs`

当 planner 收到：

- `PlannerObservation::DelegationCompleted`
- 且类型是 `ActionResult`
- 且里面带了 `merge_directive`

它现在会优先：

- 直接产出新的 `PlanningArtifact`
- 使用 directive 里的 `steps`
- 把 `queue_update_action` 写进 decision payload

而不是先退回一个通用 `Model` merge。

## 4. runtime 会按 planner payload 里的 queue action 应用队列更新

改动文件：

- `crates/runtime/src/lib.rs`

以前 delegation follow-up 的 `Append/Replace` 更多是按 `DelegationResultKind` 粗略决定。  
现在如果 planner decision payload 里已经明确给了 `queue_update_action`，runtime 会优先相信 planner 的显式决定。

这让“planner 拥有 queue 更新语义”这件事真正成立，而不是 runtime 再二次猜测。

## 5. session trace 会显示 merge directive 痕迹

改动文件：

- `crates/session/src/lib.rs`

现在这些节点会显示更多信息：

- `DelegationCompleted`
- `PlannerObservation::DelegationCompleted`

除了 payload 预览，还会显示 merge 指向的下一步 instruction。  
这样 trace 不只是看到“delegation 完成了”，还能看到“它让 parent queue 接着跑哪一步”。

# 关键知识

## 为什么这里要单独加 `DelegationMergeDirective`

因为它和 `result_payload` 是两种语义：

- `result_payload` 说的是“我产出了什么”
- `merge_directive` 说的是“parent 接下来应该怎么接”

把它们混在一个 JSON blob 里也能工作，但会让 planner/runtime/session 都要自己去拆字段。  
把 directive 提升成 typed 字段之后，后面的控制链就更稳定：

- replay 更直接
- planner 更容易消费
- runtime 不用反复做 JSON 猜测

## 为什么 planner 要优先接受 directive，而不是继续统一走 model merge

因为 child action 已经拿到了最贴近执行现场的结果。  
如果它已经明确给出下一步 steps，再退回 model merge，等于多走一层猜测，也更容易丢语义。

这里的原则是：

- **有显式控制指令时，优先执行显式控制指令**
- **没有时，再回退到 model merge**

# 补充知识

## 补充 1：控制协议和结果协议最好分开

很多系统一开始会把“结果内容”和“下一步控制信息”都塞在同一个 JSON 里。  
短期看很省事，但一旦进入 replay、trace、resume，这种混合协议会很快变脆。

这次加 `DelegationMergeDirective`，本质上就是把“结果层”和“控制层”拆开。

## 补充 2：runtime 不该重新推断 planner 已经明确说过的事

如果 planner payload 已经写明 `queue_update_action=Replace`，runtime 再按 `DelegationResultKind` 去猜一次，就会形成“双重真相源”。  
这次的一个关键收口，就是让 runtime 优先使用 planner 的显式 action。

# 验证

这次实际跑了：

```bash
cargo fmt
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib delegation
cargo test -p xagents-session --lib
cargo test
```

# 未覆盖项

这次还没有做：

- 没有让 `KnowledgeResult` 也支持 typed merge directive
- 没有支持 `Stop + empty queue` 这类“只终止不接续”的 delegation directive
- 没有把 CLI 展示层升级成专门渲染 merge directive 的视图
