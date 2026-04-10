# 0020 wire model provider into natural language worker

## 这次改了什么

这次把 `brain binding` 从“只做名字校验”推进到“可以真的实例化 provider”，并且把 worker 的自然语言分支接到了 `model provider`：

- `BrainRegistry` 现在是 factory-based registry
- profile 的 `brain_bindings` 现在可以解析出真实 provider 实例
- worker 收到非工具前缀输入时，优先走 `model provider.complete(...)`

这意味着 runtime 第一次真正开始消费 `brain_bindings`，而不是只在启动前做静态检查。

## 为什么这一步重要

如果 runtime 对自然语言输入仍然只回退到假 `shell` 命令，它虽然能跑通流程，但离 Claude Code 风格系统的核心链路还差一层关键事实：

- 工具调用是一类执行路径
- 模型推理是另一类执行路径

这两条路径都应该是 worker 的正式执行手段，而不是把自然语言输入硬塞进 shell placeholder。

所以这一步的重点不是“做真实模型”，而是先把执行槽位摆正。

## BrainRegistry 现在是什么结构

之前的 `BrainRegistry` 只记录：

- 绑定名
- 绑定类型

现在它改成三套 factory：

- model factory
- knowledge factory
- action factory

这样它不仅能回答“这个 binding 合不合法”，还能回答“给我一个 provider 实例”。

目前仍然只内置 placeholder：

- `model.stub`
- `knowledge.placeholder`
- `action.placeholder`

但边界已经从校验层推进到装配层。

## runtime 是怎么消费它的

worker turn 现在先判断输入是不是工具前缀：

- 是工具前缀：继续走 `ToolCall -> PermissionGate -> ToolExecutor`
- 不是工具前缀：尝试按 profile 解析 `model provider`

如果 profile 中有 model binding，就构造 messages 后调用：

```rust
model_provider.complete(&messages, &profile)
```

恢复场景下，runtime 会把 rebuilt planner prompt 放进一条 `System` message，再把用户请求放进 `User` message。

这让“resume 后的自然语言请求”第一次真正走上了模型推理入口，而不是 shell fallback。

## 为什么还保留 fallback placeholder tool call

因为不是所有 profile 都一定有 model binding。

如果某个 profile 没配 model provider，而输入又不是工具前缀，runtime 仍然需要有一个最小可运行回退，不然就会直接把 Phase 1 骨架打断。

所以当前策略是：

- 有 model provider 就走 model path
- 没有 model provider 才回退到旧的 placeholder tool path

这是一种过渡性的工程决策，后面等 domain profile 更明确后，可以把“无 model provider 的自然语言输入”改成显式错误。

## 这次怎么验证

执行：

```bash
cargo test
```

重点看这些覆盖：

- `BrainRegistry` 能解析出 provider 实例
- 重复 model binding 会被拒绝
- `coding-default` 的自然语言输入会走 model provider placeholder
- resume 场景下会把 planner prompt 带进 model provider 输入

## 没做什么

这次没有做这些事情：

- 没接真实 LLM API
- 没接 knowledge/action 的真实调用路径
- 没把 tool path 和 model path 统一成更抽象的 executor trait
- 没改变 session 持久化协议

## 补充知识

一个很重要的系统设计习惯：

不要把“模型调用”伪装成“工具调用”。它们在产品上都属于执行，但在架构上是两类不同能力源，应该尽早分开。

另一个 Rust 实践点：

先用 `fn() -> Arc<dyn Trait>` 这种最小 factory 形式把 registry 跑通，比一开始就上复杂 DI 容器更稳。等后面真的出现共享状态、连接池、缓存生命周期问题，再升级也不迟。
