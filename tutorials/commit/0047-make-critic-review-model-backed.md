# 0047: 让 critic review 先走 model provider

这一步的目标很具体：把 `critic` 从“runtime 里硬编码的一句占位文本”推进到“优先走 model provider 的审查回合”。

对应提交主题：

- `Runtime: make critic review model-backed`

## 为什么这一步重要

虽然前一步已经把 `critic review` 结构化成了 `CriticReviewObservation`，但 critic 回合本身还是假的。

之前的执行方式本质上是：

```rust
let critique = format!("critic review: investigate failure path for input `{prompt}`");
```

也就是说：

- coordinator 知道可以派一个 critic
- runtime 知道 critic 产物会回流
- 但 critic 自己并没有真的使用任何 `brain`

这和 Claude Code 风格还有一个明显距离：

- 它可以是保守的 review
- 但 review 本身应该是 agent 行为，不应该只是 runtime 模板字符串

## 这次怎么改

在 `crates/runtime/src/lib.rs` 里新增了两块小逻辑：

1. `critic_messages(prompt)`

它负责构造 critic 的 model 输入：

- `system`: 进入 `critic review mode`
- `user`: 当前要审查的请求

2. `execute_critic_review(...)`

它要求 profile 必须有 `model binding`，然后直接通过 `ModelProvider::complete(...)` 跑一次 review。

这样 critic 就不再是 runtime 硬编码文本，而是正式复用 `brains` 这一层能力。

## runtime 的保守策略

这一步仍然保持保守，不会为了“更像 agent”就把稳定性打坏。

当前策略是：

- 如果 profile 能解析出 `model provider`，critic 优先走 model-backed review
- 如果 review 执行失败，回退到原来的占位审查文本
- 如果 review 超时，也回退到原来的占位审查文本

也就是说，新的路径是：

`critic -> model review -> CriticReviewObservation -> coordinator`

但失败保护仍然存在：

`critic -> fallback text review -> CriticReviewObservation -> coordinator`

这样做的好处是：

- 把架构方向拉正
- 不会让已有测试和默认行为突然不稳定

## placeholder provider 也要同步

`crates/brains/src/lib.rs` 里的 `NullBrainProvider` 这次也补了一个小分支：

- 如果 system prompt 以 `critic review mode:` 开头
- 就返回一个稳定的 placeholder review 文本

例如：

```text
critic review placeholder for coding-default | request: shell:false
```

这个返回值的作用不是“模拟真实审查质量”，而是让 runtime 测试能明确区分：

- 这是普通 model path
- 还是 critic review path

## 这次测试验证了什么

最关键的验证点不是“critic 能不能输出一句话”，而是“它是不是走了正确的能力层”。

所以这次把 `critic_can_review_failed_execution` 的断言收紧成：

- 最终输出里必须出现 `critic review placeholder for coding-default`

这比只断言包含 `critic review` 更有意义，因为它证明：

- 不是旧的 runtime 模板字符串
- 而是新的 model-backed critic path

## 一个工程上的取舍

为什么这一步不直接把 critic 做成单独的 `CriticProvider` trait？

因为当前更重要的是：

- 先让 critic 成为正式的 brain-backed 行为
- 复用已有 `model provider` 边界
- 不要太早为一个还没稳定的角色再拆一层 provider abstraction

等后面真的出现：

- review prompt 需要完全独立
- critic 需要和普通 model 用不同 provider
- critic 有单独的预算/路由/输出契约

再拆 `CriticProvider` 才更合适。

现在先复用 `ModelProvider`，工程上更稳。

## 两个入门补充知识

### 1. “把角色接到已有抽象上”通常比“先发明新抽象”更划算

如果一个新角色本质上还是调用同一类模型能力，那第一步通常应该：

- 先复用现有 provider
- 再通过 prompt / contract 区分角色

只有在复用真的开始妨碍演进时，才拆新 trait。

### 2. fallback 是演进 runtime 的关键护栏

在 agent runtime 里，把新路径做成：

- success 走新实现
- failure / timeout 回退旧实现

往往比“全量切换”更适合连续迭代。

因为这能让你先验证结构方向，再逐步提高默认依赖度。

## 这次怎么验证

执行：

```bash
cargo fmt
cargo test
```

全部通过后，再提交这一个 feature slice。
