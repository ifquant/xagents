# 背景

前一轮已经把 `knowledge` / `action` 两条 brain path 收成了 typed provider continuation API：

- `KnowledgeProvider` 返回 `KnowledgeResponse`
- `ActionProvider` 返回 `ActionResponse`
- response 内可以直接带 `merge_directive`

但 `model` 侧还留着一条旧边界：  
`ModelProvider` 仍然直接返回字符串，然后 runtime 再去解析里面是否藏着 `ModelFollowUpDirective`。

这会带来一个明显问题：三类 provider 的契约不一致。  
`knowledge/action` 已经是“内容 + 控制”并存的 typed API，`model` 却还是“先吐文本，再让 runtime 猜控制语义”。

# 主要目标

这次提交把 `model` 侧也收口到同一套 typed continuation 边界：

- `ModelProvider::complete(...) -> ModelResponse`
- `ModelResponse` 同时携带：
  - `content`
  - `follow_up_directive`

这样 `model / knowledge / action` 三条 brain path 都进入正式的 provider-to-runtime control contract。

# 改动概览

## 1. brains crate 新增 `ModelResponse`

改动文件：

- `crates/brains/src/lib.rs`

新增：

- `ModelResponse`

它包含：

- `content: String`
- `follow_up_directive: Option<ModelFollowUpDirective>`

同时把 trait 改成：

- `ModelProvider::complete(...) -> Result<ModelResponse>`

`NullBrainProvider` 也同步改成返回 `ModelResponse`，包括：

- planner router mode
- critic review mode
- 普通 model completion

## 2. runtime 不再把 model provider 当作纯字符串来源

改动文件：

- `crates/runtime/src/lib.rs`

这次把 runtime 里剩下的旧 string 假设都清掉了：

- planner router 现在会从 `completion.content` 解析 `PlanningArtifact` / `PlanDecision`
- critic review path 会显式取 `response.content`
- worker model path 会统一先转成 `BrainCallOutput`

新增收口函数：

- `brain_call_output_from_model_response`

它和前一轮的：

- `brain_call_output_from_knowledge_response`
- `brain_call_output_from_action_response`

形成了对称结构。

## 3. model follow-up 先走 typed directive，再兼容旧文本协议

worker model path 在处理外部结果 follow-up 时，现在优先读取：

- `content.model_follow_up_directive`

只有它缺失时，才回退到旧的：

- `parse_model_follow_up_directive(&final_output)`

这意味着新的正式主路径已经是 typed directive，  
但仓库里还保留了对旧字符串协议的兼容，不会一次性把老行为链打断。

## 4. 测试 model provider 也改成走正式 typed API

改动文件：

- `crates/runtime/src/lib.rs`

测试里的：

- `FollowUpDirectiveModelProvider`
- `AppendFollowUpDirectiveModelProvider`

现在都直接返回 `ModelResponse`，并把 `ModelFollowUpDirective` 放进：

- `follow_up_directive`

而不是再把 directive 序列化成字符串交给 runtime 反解析。

# 为什么这一步重要

因为现在 provider 边界终于对齐了：

- `model` 负责返回 model 内容和后续控制建议
- `knowledge` 负责返回 retrieval 内容和 queue merge 建议
- `action` 负责返回 action 结果和 queue merge 建议

runtime 的职责变成“消费正式控制协议”，而不是“从不同 provider 的不同文本格式里猜控制语义”。

这是多 agent runtime 非常关键的一步。  
没有统一的 continuation contract，后面继续扩真实 provider、remote protocol、resume/replay 时都会越来越脆。

# 补充知识

## 补充 1：typed contract 的价值，不只是类型好看

如果 provider 直接返回 typed response：

- 编译期就知道控制字段在不在
- runtime 的职责更单纯
- 测试能直接覆盖正式路径

而不是等到运行时再看 JSON/字符串能不能被正确反解析。

## 补充 2：兼容旧文本协议是一种现实工程策略

理想状态当然是一次性删掉旧 fallback。  
但当前仓库已经有一整条 follow-up 行为链在跑，直接硬切更容易引入回归。

所以这次保留了：

- typed directive 作为主路径
- 文本解析作为兼容路径

这是更稳的收口方式。

# 验证

这次实际跑了：

```bash
cargo fmt
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test
```

# 未覆盖项

这次还没有做：

- 没有删除 `parse_model_follow_up_directive` 这条兼容路径
- 没有把 planner/critic 的 model response 再细分成更专门的 typed mode response
- 没有把 provider continuation contract 进一步导出到远程协议层
