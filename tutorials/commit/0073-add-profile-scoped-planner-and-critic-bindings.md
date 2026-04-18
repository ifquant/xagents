# 背景

上一轮已经把 `planner` 和 `critic` 从普通 `ModelProvider::complete(...)` 里拆出了显式能力入口：

- `plan(...)`
- `critique(...)`

这解决了 provider 调用面的混用问题。  
但装配层还有一个剩余问题：

- profile 仍然只有一个 `brain_bindings` 列表
- planner 和 critic 默认还是“从这个列表里正好拿到同一个 model binding”

这意味着虽然 trait 层已经拆了能力，**配置层** 还没有把它们当作独立的控制面能力看待。

# 主要目标

这次提交做的是把 planner/critic capability 正式推进到 profile 装配层：

- profile 可以显式声明 planner 用哪个 model binding
- profile 可以显式声明 critic 用哪个 model binding

这样运行时控制面不再默认绑死在“worker model 恰好也是 planner/critic model”的假设上。

# 改动概览

## 1. `AgentProfile` 新增显式装配字段

改动文件：

- `crates/core/src/lib.rs`

新增字段：

- `planner_brain_binding: Option<String>`
- `critic_brain_binding: Option<String>`

并且用 `#[serde(default)]` 保持兼容：

- 老 profile JSON 里没有这两个字段时，仍然能成功读取

默认策略是：

- `coding-default`：两者都显式指向 `model.stub`
- `domain-blank`：两者都是 `null`

## 2. `BrainProviders` 新增专用 provider 槽位

改动文件：

- `crates/brains/src/lib.rs`

`BrainProviders` 现在不只保留：

- `model`

还新增：

- `planner_model`
- `critic_model`

这样 runtime 不必每次临时猜“要不要复用同一个 model provider”，而是直接从已解析好的装配结果里拿。

## 3. `BrainRegistry` 开始校验并解析 profile-scoped model binding

这次新增了：

- `validate_model_binding(...)`

它会确保显式指定的 binding：

- 存在
- 并且确实是 `Model` 类型，而不是 knowledge/action

`resolve_for_profile(...)` 也升级了：

- 先按 `brain_bindings` 解析 worker path 所需 provider
- 再按 `planner_brain_binding` / `critic_brain_binding` 解析控制面专用 provider
- 如果这两个字段为空，则回退到默认 worker model

## 4. runtime 改成显式使用 planner/critic provider 槽位

改动文件：

- `crates/runtime/src/lib.rs`

### planner router

`ModelBackedPlannerRouter` 现在优先从：

- `providers.planner_model`

取 provider。

### critic review

`execute_critic_review()` 现在优先从：

- `providers.critic_model`

取 provider。

这意味着 runtime 终于不再把 planner/critic 自动绑定到 worker model 上，而是遵从 profile 装配结果。

## 5. profile 校验现在会拒绝错误的 planner/critic binding

`CapabilityRegistry::validate_profile(...)` 新增了对这两个字段的校验。

例如：

- `planner_brain_binding = "knowledge.placeholder"`

现在会直接失败，因为它不是 model provider。

这样错误能在 profile 校验阶段暴露，而不是等到运行时 planner/critic 真被调用时才炸。

## 6. 增加了两类关键测试

### brains 测试

验证：

- `resolve_for_profile()` 会为 `coding-default` 解析出 `planner_model` / `critic_model`
- 非 model 的 planner binding 会被拒绝

### runtime 测试

验证：

- planner 可以使用显式 `planner_brain_binding`
- critic 可以使用显式 `critic_brain_binding`
- 即使 worker model 还是另一个 binding，也不会把控制面错误地落回默认 worker model

# 为什么这一步重要

因为一个系统是否真的“装配化”，关键不只是 trait 有没有拆开，还要看 profile 能不能把这些能力显式表达出来。

如果 profile 里仍然只有：

- `brain_bindings`

那 planner/critic 依然是隐式能力。  
只有当 profile 能直接说：

- planner 用谁
- critic 用谁

控制面装配才算真正进入配置层。

这对后面继续对齐 Claude Code 很重要，因为真实系统里：

- worker model
- planner model
- critic model

未必总是同一个能力源。

# 补充知识

## 补充 1：配置层和 trait 层的拆分要成对出现

很多架构演进会先把 trait 拆好，但忘了配置还停在旧抽象上。  
这样代码结构看起来进步了，实际装配能力却没变。

这次就是把“trait 层拆分”继续推进到“profile 层拆分”。

## 补充 2：`serde(default)` 对 profile 演进很重要

profile 文件是持久化配置，不像内存结构可以随便破坏兼容性。  
如果新增字段不加默认值：

- 老 profile 会直接加载失败

所以这种渐进式 profile 演进里，`serde(default)` 是非常实用的兼容手段。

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

- 没有把 planner/critic binding 从 `brain_bindings` 体系彻底独立成新的 registry 命名空间
- 没有支持为 planner/critic 绑定单独的 budget / timeout policy
- 没有把这层 profile-scoped capability 装配扩展到远程 protocol / daemon / GUI 配置面
