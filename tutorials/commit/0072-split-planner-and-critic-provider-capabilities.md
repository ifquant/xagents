# 背景

前一轮已经把 `ModelProvider` 的输出收成了 typed `ModelResponse`，并加入了：

- `Completion`
- `PlannerArtifact`
- `CriticReview`

这已经比纯字符串强很多，但还有一个没完全解决的问题：

- planner routing 还是通过 `complete(...)` 这条入口拿 planner 输出
- critic review 也还是通过 `complete(...)` 这条入口拿 critique

也就是说，虽然 response 被 typed 化了，但 **调用面** 还是混在一起。

这会带来两个问题：

1. provider 的能力边界不够清楚  
   看 trait 时，还是会以为它主要只有一个 “complete” 能力。
2. runtime 还要知道“当前这次 complete 是普通 completion，还是 planner mode，还是 critic mode”  
   这会把控制面的语义继续塞进调用约定里。

# 主要目标

这次提交要解决的是“能力边界”，不是再加更多 response 字段。

目标是把 `ModelProvider` 拆出两个显式专用入口：

- `plan(...)`
- `critique(...)`

让 runtime 在 planner 和 critic 两条路径上优先调用专用 API，而不是继续复用普通 completion 面。

# 改动概览

## 1. `ModelProvider` 新增两个专用能力入口

改动文件：

- `crates/brains/src/lib.rs`

trait 现在除了：

- `complete(...) -> ModelResponse`

还新增了：

- `plan(request, planner_prompt, profile) -> Result<Option<PlanningArtifact>>`
- `critique(prompt, profile) -> Result<Option<String>>`

这两个方法默认返回 `Ok(None)`，意味着：

- 老 provider 不会立刻被打断
- runtime 可以逐步迁移到新能力边界

## 2. `NullBrainProvider` 开始直接实现 planner / critic 能力

以前 `NullBrainProvider` 在 planner/critic 模式下，是通过 `complete(...)` 里的 system message 分支来判断当前模式。

现在它变成了更清楚的结构：

- `complete(...)` 只负责普通 worker completion
- `plan(...)` 直接返回 `PlanningArtifact`
- `critique(...)` 直接返回 critique 文本

这一步很关键，因为 built-in provider 本身开始遵守新边界，runtime 才不会一直被迫兼容“所有模式都从 complete 里挤出来”的旧设计。

## 3. runtime 优先走专用 planner / critic 入口

改动文件：

- `crates/runtime/src/lib.rs`

### planner router

`ModelBackedPlannerRouter` 现在会先调用：

- `model_provider.plan(...)`

如果 provider 返回：

- `Some(artifact)`

就直接使用这个 artifact。  
只有当 provider 没实现这项能力时，才回退到旧路径：

- 调 `complete(...)`
- 再从 `ModelResponse` / `content` 里取 planner 结果

### critic review

`execute_critic_review()` 也一样，先调：

- `model_provider.critique(...)`

如果 provider 返回：

- `Some(critique)`

就直接使用。  
只有没有实现时，才回退到旧的 `complete(...)` 路径。

## 4. 测试 provider 改成真正实现专用能力

为了证明 runtime 真在走新入口，而不是看起来支持，实际上还在复用旧路径，这次测试里的专用 provider 也一起改了：

- `TypedPlannerArtifactModelProvider`
- `TypedCriticReviewModelProvider`

它们现在：

- `complete(...)` 只返回普通 completion
- planner/critic 结果分别通过 `plan(...)` / `critique(...)` 提供

这样测试覆盖的是“真正的 capability split”，不是同一路 API 下的 mode 分支。

## 5. brains 测试也从“检查 complete 的模式分支”改成“检查专用能力”

`NullBrainProvider` 的测试也同步更新：

- 不再测试 `complete(...)` 会不会偷偷返回 planner/critic 结果
- 改为测试 `plan(...)` / `critique(...)` 是否直接暴露这些能力

这和新的设计方向是一致的。

# 为什么这一步重要

因为 Claude Code 风格 runtime 的关键不是只有“model 能返回什么”，还包括“runtime 是怎么调用 model 能力的”。

如果 planner、critic、worker completion 都挤在同一个调用面上：

- provider 的接口会越来越含糊
- runtime 会越来越依赖 mode 约定
- 后面接真实模型、远程桥接、provider registry 时都会更难收口

把 capability boundary 拆开之后，结构就清楚很多：

- `complete` 是普通 worker completion
- `plan` 是 planner capability
- `critique` 是 critic capability

这比只在 `ModelResponseKind` 里分类型更进一步，因为它不只是“返回值不同”，而是“调用入口也不同”。

# 补充知识

## 补充 1：默认返回 `Option` 是渐进式重构里很实用的手法

如果这里直接强制所有 provider 都必须实现：

- `plan`
- `critique`

那一次性改动面会很大，旧测试和旧 provider 也会一起断掉。

这次用：

- `Result<Option<T>>`

的好处是：

- provider 可以逐步声明自己支持哪些专用能力
- runtime 也能逐步把旧 fallback 缩小

这是一种很稳的接口迁移方式。

## 补充 2：控制面拆分时，要同时看“返回值边界”和“调用边界”

很多时候工程师会先想到把返回值 typed 化，但忽略了调用面仍然混用。

实际上：

- 只改返回值，不改调用边界，系统还是容易继续混
- 返回值和调用面一起拆，runtime 才会真正变干净

这次就是典型例子。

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

- 没有把 `ModelResponseKind::PlannerArtifact` / `CriticReview` 从兼容层彻底删掉
- 没有把 `ModelProvider` 进一步拆成独立的 planner trait / critic trait
- 没有把这组 provider capability boundary 扩展到远程 protocol / daemon 层
