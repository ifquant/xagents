# 背景

上一轮已经把 `ModelProvider` 从“直接返回字符串”升级成了：

- `ModelProvider::complete(...) -> ModelResponse`

并且 `ModelResponse` 可以显式携带：

- `content`
- `follow_up_directive`

这一步已经让 `model` 路径和 `knowledge/action` 路径在 continuation contract 上对齐了很多。  
但还留了一个结构问题：

- planner router 仍然把 model 返回当作一段文本，再尝试解析成 `PlanningArtifact`
- critic review 也还是把 model 返回当作一段文本，再把它当 critique 用

也就是说，`model` 虽然进入了 typed response 时代，但 planner/critic 这两种“模式语义”还没有进入 typed contract。

# 主要目标

这次提交做的事很明确：

- 把 `ModelResponse` 从“统一壳子”继续推进成“带显式 mode payload 的 response”
- 让 planner mode 和 critic mode 直接返回 typed payload
- 让 runtime 优先消费这些 typed payload，而不是继续靠字符串解析

# 改动概览

## 1. brains crate 为 `ModelResponse` 增加显式 kind

改动文件：

- `crates/brains/src/lib.rs`

新增：

- `ModelResponseKind`

它目前有三类：

- `Completion`
- `PlannerArtifact(PlanningArtifact)`
- `CriticReview { critique }`

于是 `ModelResponse` 现在不只是：

- `content`
- `follow_up_directive`

还会带：

- `kind`

同时新增了几个更明确的构造器：

- `ModelResponse::new(...)`
- `ModelResponse::planner_artifact(...)`
- `ModelResponse::critic_review(...)`

## 2. built-in `NullBrainProvider` 的 planner/critic 输出改成 typed mode

以前内置 provider 在 planner mode 里其实只是返回一段 JSON 字符串；  
critic mode 则只是返回一段 critique 文本。

现在：

- planner mode 返回 `ModelResponseKind::PlannerArtifact`
- critic mode 返回 `ModelResponseKind::CriticReview`

这样 built-in provider 自己就先遵守了这条新 contract，而不是只让 runtime 和测试去适配。

## 3. runtime 优先消费 typed planner/critic payload

改动文件：

- `crates/runtime/src/lib.rs`

这次把两个关键消费点改了：

### planner router

`ModelBackedPlannerRouter` 现在会先看：

- `completion.kind`

如果它已经是：

- `ModelResponseKind::PlannerArtifact(artifact)`

就直接使用这个 `artifact`。  
只有不是这种 typed payload 时，才回退去解析 `completion.content`。

### critic review

`execute_critic_review()` 现在也会先看：

- `ModelResponseKind::CriticReview { critique }`

如果命中，就直接返回 typed critique。  
只有没命中时，才回退到 `response.content`。

## 4. 增加针对性测试，验证 runtime 真在吃 typed kind

这次加了两类测试：

### brains 测试

验证 `NullBrainProvider` 在：

- planner mode
- critic mode

下已经会返回正确的 typed kind，而不是继续只吐普通 completion。

### runtime 测试

新增专门的测试 provider：

- `TypedPlannerArtifactModelProvider`
- `TypedCriticReviewModelProvider`

它们故意把 `content` 设成无意义值，例如：

- `not-json`
- `not-a-critique`

然后只靠 `kind` 提供真实控制语义。

这样测试能证明一件关键事实：  
runtime 确实优先消费 typed kind，而不是“看起来支持 typed，实际上还是偷偷靠字符串兜底”。

# 为什么这一步重要

因为这一步补的是“模式边界”。

以前 `model` provider 有三种完全不同的用途：

- 普通 worker completion
- planner route
- critic review

但接口表面上都长得像“返回一段字符串”。  
这会让 runtime 一直承担“猜当前这段字符串到底属于哪种模式”的负担。

现在这三种模式终于开始显式分流：

- `Completion` 就是普通 completion
- `PlannerArtifact` 就是 planner 输出
- `CriticReview` 就是 critic 输出

这对后面继续对齐 Claude Code 很关键，因为 planner 和 critic 都不是“普通聊天补全文本”，而是 runtime 控制面的一部分。

# 补充知识

## 补充 1：typed response 不只是减少 parse 错误，它还会收紧职责边界

当 provider 返回一个明确的 `PlannerArtifact` 时：

- provider 负责产出 planner 决策
- runtime 负责执行 planner 决策

两边职责非常清楚。

如果 provider 只返回字符串，runtime 就会被迫承担一部分“解释 provider 意图”的工作。  
这在规模变大后很容易变脆。

## 补充 2：测试里故意给 `content` 填垃圾值，是一种有效的反回退验证

如果测试 provider 同时给出：

- 正常 JSON content
- typed payload

就很难证明 runtime 到底吃的是哪条路径。

反过来，故意把 `content` 做坏，再看功能是否仍然通过，是验证“typed 主路径真的生效”的好办法。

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

- 没有把 `ModelProvider` 进一步拆成独立的 planner trait / critic trait
- 没有删除 planner/critic 对 `response.content` 的 fallback
- 没有把这些 mode-specific payload 导出到远程 protocol 层
