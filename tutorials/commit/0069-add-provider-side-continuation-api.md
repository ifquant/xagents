# 背景

前几轮已经把 delegation 的 continuation contract 做出来了：

- child `ActionResult` 可以带 `merge_directive`
- child `KnowledgeResult` 也开始能带 `merge_directive`
- parent planner 会优先接受这些 directive，直接改写 queue

但当时还有一个明显的问题：  
provider 和 runtime 之间的边界还不够干净。knowledge/action provider 仍然主要返回 `Value`，runtime 再从 JSON 里把 `merge_directive` 反解析出来。这能工作，但不够稳。

# 主要目标

这次提交做的是把这条 continuation contract 正式提升到 provider API：

- `KnowledgeProvider` 返回 typed `KnowledgeResponse`
- `ActionProvider` 返回 typed `ActionResponse`
- response 里显式带 `content` 和 `merge_directive`

这样 continuation 就不再只是“provider 输出 JSON 的约定”，而是正式的 Rust 接口。

# 改动概览

## 1. brains crate 新增 typed provider response

改动文件：

- `crates/brains/src/lib.rs`

新增：

- `KnowledgeResponse`
- `ActionResponse`

它们都包含：

- `content`
- `merge_directive`

同时修改 trait：

- `KnowledgeProvider::retrieve(...) -> Result<KnowledgeResponse>`
- `ActionProvider::invoke(...) -> Result<ActionResponse>`

`NullBrainProvider` 也同步改成返回这些 typed response。

## 2. runtime 不再从 provider 输出字符串里反推 continuation

改动文件：

- `crates/runtime/src/lib.rs`

新增内部类型：

- `BrainCallOutput`

它把 provider 层结果收口成：

- `display_output`
- `delegation_payload`
- `merge_directive`

这样 runtime 在 worker brain path 成功后，可以直接拿到：

- 给用户/trace 用的展示文本
- 给 delegation contract 用的结构化 payload
- 给 planner continuation 用的 merge directive

而不是先 stringify，再 parse 回去。

## 3. `worker_delegation_result()` 改成直接接 typed payload

以前它更多依赖：

- `produced_output`
- `result_contract`
- 再根据字符串内容反推出 payload 和 directive

现在它改成直接接收：

- `delegation_payload: Option<Value>`
- `merge_directive: Option<DelegationMergeDirective>`

只有在这些显式字段缺失时，才回退到旧的字符串推导逻辑。

这让 provider continuation 的信息流变成：

`provider response -> runtime brain output -> delegation result -> planner observation`

中间不再强依赖文本往返。

## 4. 测试 provider 改成真正走 typed API

改动文件：

- `crates/runtime/src/lib.rs`

测试里的：

- `DirectiveActionProvider`
- `DirectiveKnowledgeProvider`

现在都直接返回 typed response，而不是把 `merge_directive` 塞在 JSON `content` 里。

这样测试验证的就是新的正式协议，而不是旧协议的兼容路径。

# 关键知识

## 为什么要把 continuation 从 JSON 约定升级成 trait 返回值

因为“能跑”和“边界稳定”不是一回事。

如果 continuation 只存在于 JSON 约定里，会有几个问题：

- provider 可能少字段，编译期看不出来
- runtime 只能在运行时反序列化失败
- 一旦 JSON 形状稍变，就容易把控制语义搞丢

把它提升成 typed response 之后：

- provider 编译期就知道自己要返回什么
- runtime 不需要每次都猜
- contract 才开始真正稳定

## 为什么 runtime 里还保留了 fallback

因为当前代码并不是从零开始，而是在已有 delegation contract 上继续收口。  
完全去掉 fallback 风险更高，也更容易把现有行为链一次性打断。

所以这次的策略是：

- **主路径走 typed continuation**
- **兼容路径保留必要 fallback**

这是更适合当前阶段的工程取舍。

# 补充知识

## 补充 1：好的 orchestration 边界通常是“内容”和“控制”并存

provider 返回的不只是“内容内容内容”。  
在多 agent runtime 里，child agent/provider 往往还需要返回：

- 结果内容
- 下一步控制建议

把这两种信息同时设计进 response，才能真正支持可持续推进的编排链路。

## 补充 2：先在测试 provider 上验证新接口，是很稳的收口方式

像这次的 typed response，如果直接先改真实 provider，定位问题会更复杂。  
先让测试 provider 完整走通：

- typed response
- runtime 消费
- planner 接续
- queue 更新

能更快确认新边界是否成立。

# 验证

这次实际跑了：

```bash
cargo fmt
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib delegation
cargo test
```

# 未覆盖项

这次还没有做：

- 没有把 model provider 也统一进类似的 typed continuation response
- 没有抽出 knowledge/action 共用的 provider response helper API
- 没有删除 runtime 中剩余的少量 fallback 推导逻辑
