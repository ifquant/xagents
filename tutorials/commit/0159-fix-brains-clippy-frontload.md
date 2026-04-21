# 0159: 修掉 brains 里的 clippy frontload 告警

这次提交只处理 `xagents-brains` 里三个很具体的 `clippy -D warnings` 问题：

- `ModelResponseKind::PlannerArtifact` 太大，触发 `large_enum_variant`
- `repeat last output` 那段有一层可合并的嵌套判断，触发 `collapsible_if`
- `serialize_frontloaded_control_follow_up_artifact` 参数太多，触发 `too_many_arguments`

行为没有改，主要是把表达方式收紧，让 lint 能过，也让后续维护更容易。

## 为什么要做

`clippy -D warnings` 的意义不是“挑剔语法”，而是逼我们把 API 和辅助函数写得更贴近真实意图。

这几个告警都说明了同一件事：

- enum 里直接塞大对象，代价高
- 只有解构用途的嵌套 `if`，可读性不比链式条件更好
- 一串裸参数很难一眼看懂，容易把调用点写散

## 改了什么

1. 把 `ModelResponseKind::PlannerArtifact` 改成 `Box<PlanningArtifact>`，只在构造点做了最小改动。
2. 把 `repeat last output` 的判断改成单层 `if ... && let Some(...)`，保留原来的 shell 回放行为。
3. 把 `serialize_frontloaded_control_follow_up_artifact` 的入参收进一个小配置结构体，调用点更明确。
4. 新增这篇中文教程，记录这次 lint 修复的边界和验证方式。

## 验证

1. `cargo fmt`
2. `cargo clippy -p xagents-brains --all-targets --all-features -- -D warnings`
3. `cargo test -p xagents-brains --lib`

## 不包含

1. 不改 planner 语义。
2. 不改 frontloaded control artifact 的 payload 结构。
3. 不碰 `xagents-runtime` 的匹配逻辑。

## 一个小知识点

如果一个 enum 变体明显比其他变体大，`Box<T>` 往往是最稳的修法。  
它把大对象从枚举本体里挪到堆上，能直接消掉 `large_enum_variant`，而且调用方通常只需要改一个构造点。

再补一个实用习惯：如果一个 helper 的参数开始变成“横排一长串”，优先考虑一个小 struct。  
这样调用点会更像“传一组有名字的配置”，而不是“记住一串位置参数顺序”。
