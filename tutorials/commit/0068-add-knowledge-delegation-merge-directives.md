# 背景

上一轮已经让 `ActionResult` delegation 可以带回 typed `merge_directive`，parent planner 会优先接受 child 给出的后续步骤，而不是统一退回 model merge。  
但 `KnowledgeResult` 还停在较弱的路径上：即使 child knowledge 已经知道下一步该做什么，parent 仍然大多只能把它当成“再交给 model 看看”。

# 主要目标

这次提交把 `knowledge` 侧也拉到同一条主线上：

- child knowledge 结果允许携带 typed `merge_directive`
- runtime 会把这份 directive 保留下来
- planner 会优先接受它并更新 parent queue

这样 `knowledge` 和 `action` 两条 child-to-parent continuation contract 就开始统一了。

# 改动概览

## 1. runtime 扩展 `delegation_merge_directive()` 的适用范围

改动文件：

- `crates/runtime/src/lib.rs`

之前这里只对 `ActionResult` 生效。  
现在它会同时接受：

- `DelegationResultKind::ActionResult`
- `DelegationResultKind::KnowledgeResult`

也就是说，只要 knowledge provider 返回的 JSON 里有 `merge_directive`，runtime 就会把它提炼成 typed `DelegationMergeDirective`。

## 2. built-in planner 允许 knowledge delegation 也优先走 directive

改动文件：

- `crates/brains/src/lib.rs`

planner 之前只对 action delegation 的 directive 做优先消费。  
现在条件扩展成：

- `KnowledgeResult`
- `ActionResult`

只要 observation 里已经带了 `merge_directive`，planner 就优先把它变成新的 `PlanningArtifact`，并把 `queue_update_action` 写进 decision payload。

## 3. 增加真正走 runtime 的 knowledge directive 测试

改动文件：

- `crates/runtime/src/lib.rs`

新增了一个 `DirectiveKnowledgeProvider`，它会返回：

- 结构化 knowledge payload
- 一个 `Append` 风格的 `merge_directive`

测试验证了整条链：

1. child knowledge 完成
2. `DelegationCompleted` 带上 `KnowledgeResult + merge_directive`
3. planner 接受 directive
4. parent queue 按 `Append` 更新
5. follow-up step 真正执行

## 4. 文档同步

改动文件：

- `README.md`

README 现在不再只说 action 能带 merge directive，而是明确说明 knowledge/action 两类结构化 child 结果都可以走这条更强的 continuation contract。

# 关键知识

## 为什么 knowledge 也需要 merge directive

因为 knowledge child 并不只是“返回一段资料”。  
很多时候它已经知道接下来该做什么，例如：

- 再读某个文件
- 跑某个 shell/search step
- 切到总结步骤

如果这些都要回到 model 去二次推理，child knowledge 的价值就只剩下“提供原料”，而不是“参与推进任务”。  
这和 Claude Code 风格里更强的闭环还差一步。

## 为什么这次选择先做 `Append`

因为 knowledge 常见的后续动作是“在现有任务上继续追加下一步”，而不是完全替换整个 parent queue。  
`Append` 更接近：

- 查到信息后继续执行
- 在已有任务基础上接着做

后面如果发现某些 knowledge 子任务天然适合 `Replace`，再扩就行。

# 补充知识

## 补充 1：同一种 contract 最好别只支持一种 provider 类型

如果 `merge_directive` 只在 action 里可用，系统很容易变成：

- action 是强 continuation
- knowledge 是弱 continuation

这会让 planner/runtime 在概念上越来越分叉。  
把 knowledge 也拉进来，contract 才开始真正通用。

## 补充 2：测试 provider 是很适合做 orchestration contract 验证的

像这次的 `DirectiveKnowledgeProvider`，并不是为了模拟真实产品逻辑，而是为了把“provider 返回 JSON -> runtime 提取 directive -> planner 接受 -> queue 更新”这条链单独钉死。  
这种测试非常适合验证编排协议，而不必依赖复杂的外部系统。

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

- 没有为 `KnowledgeResult` 设计更细的 retrieval schema
- 没有支持 knowledge directive 的 `Stop` 语义
- 没有把 knowledge/action directive 提升成统一的 provider-side helper API
