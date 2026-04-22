# 背景

前几片已经把 schema bundle 的协议事实逐步集中到了 `crates/protocol`：

- 顶层 key 常量
- object schema key 常量
- `SchemaBundle` lookup API

CLI 测试最近也已经切回这套协议入口，不再自己手写一份 schema 顶层分发逻辑。

但 README 这边还停留在一个比较松的表述：

- `execution_event` 暴露 `oneOf`
- “这五个 schema 都保持 `type = object`”

这句话虽然方向没错，但缺少一个重要点：**到底是哪五个**。如果文档只写数量，不显式写成员名，后面顶层 contract 变化时，README 很容易表面上没错，实际上已经和协议层漂开。

# 主要目标

这次的目标是把 README 里的 schema shape 约定也提升成显式契约：

- 继续保留 `execution_event` 是 `oneOf`
- 但把 object-shape 的五个顶层 schema 明确列出来
- 同时让 CLI 的 README 守卫直接按 `SCHEMA_BUNDLE_OBJECT_SCHEMA_KEYS` 去校验

这样协议层、CLI 测试层、README 说明层，三边对的是同一组成员，而不是“一边列成员，一边只写数量”。

# 改动概览

这次改了两个文件：

- `README.md`
- `crates/cli/src/main.rs`

并新增教程：

- `tutorials/commit/0352-enumerate-readme-object-schema-contract.md`

README 的 schema section 现在改成了两层写法：

1. `execution_event` 单独说明为 `oneOf` variant schema
2. object schema 的顶层成员单独列出：
   - `planner_context_packet`
   - `tool_call`
   - `tool_result`
   - `session_snapshot`
   - `session_compaction`

CLI 测试里，`readme_documents_current_schema_bundle_contract()` 也同步增强：

- 先校验 README 继续包含全部顶层 schema key
- 再校验 `execution_event` 的 `oneOf` 描述
- 最后按 `SCHEMA_BUNDLE_OBJECT_SCHEMA_KEYS` 检查 README 是否显式列出所有 object-shape 成员

# 关键知识

## “写数量”不如“写成员”

文档里写“这五个 schema”有一个典型问题：它要求读者先自己从上下文反推“是哪五个”。一旦上下文挪动、插入新字段，或者阅读者只是快速扫一眼，信息就会变得模糊。

而写成显式成员列表有两个直接好处：

- 读者不用推断，看到名字就知道 contract 包含哪些对象
- 自动化守卫更容易直接对齐协议常量，不必靠自然语言数量描述兜底

这类文档收口看起来像小事，但它实际上是在减少未来“README 看着对，实际已经漂了”的概率。

## README 守卫最好校验“成员集合”，不是只校验一句总结

如果测试只断言 README 里存在“以下顶层 schema 都保持 `type = object`”这句话，那么文档作者即使漏写了某个成员，测试也不会报警。

所以更稳的做法是：

- 保留总结句，帮助阅读
- 再逐个校验成员名，帮助守约

这就是“面向人类的概览”和“面向演进的护栏”同时存在的典型例子。

# 补充知识

## README 也可以是协议面的一部分

很多项目把 README 当成纯介绍页，但对 `xagents` 这种还在快速演进的平台仓来说，README 其实已经承担了一部分“外部可见 contract”的作用，例如：

- CLI 子命令说明
- schema bundle 顶层导出对象
- state 持久化目录

这意味着 README 不是单纯的宣传材料，它也是一个需要被测试守护的接口说明面。

## 常量复用的真正意义是减少漂移点

这里 CLI 测试复用了 `SCHEMA_BUNDLE_OBJECT_SCHEMA_KEYS`，重点不是“少打一遍字”，而是减少独立事实来源的数量。

同一套成员集合如果散落在：

- protocol
- cli
- README
- test

四个位置各写一次，长期来看一定会漂。能让其中至少两层直接复用同一来源，就已经能显著降低维护成本。

# 验证

本次至少应验证：

```bash
cargo fmt --check
cargo test -p xagents-cli
```

# 未覆盖项

这次没有改：

- `crates/protocol` 的 schema 结构
- `xagents-cli schema` 的实际输出
- `runtime / brains / session` 的行为逻辑

本片只是在 README 和 README 守卫层，把 object-shape 的 schema contract 进一步显式化。
