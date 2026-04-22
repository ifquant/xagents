# 背景

前一片提交刚把 `crates/protocol` 里的 schema bundle 收口成了 `SchemaBundle::schema(...)` 和 `SchemaBundle::object_schema(...)` 两个 lookup API。那一层已经不再要求调用方自己手写一份顶层字段分发表。

但 `crates/cli` 里的 schema 输出测试还停留在旧形态：先把 pretty JSON 解析成原始 `serde_json::Value`，然后到处手写 `.get("planner_context_packet")`、`.get("tool_result")` 这类访问逻辑。这样虽然能测，但 CLI 自己又在复制一份 bundle 顶层契约，和上一片“集中协议入口”的方向并没有真正对齐。

# 主要目标

这次的目标不是改变 `xagents-cli schema` 的输出，而是把 CLI 测试面也切到统一协议入口：

- schema 输出仍然是 pretty JSON
- 但测试先反序列化成 `SchemaBundle`
- 再通过 `SchemaBundle::schema(...)` / `object_schema(...)` 验证契约

这样 CLI 和 protocol 会共享同一套 bundle lookup 入口，后续如果顶层 schema contract 变化，测试面也更不容易各自漂移。

# 改动概览

本次只改了一个主文件：

- `crates/cli/src/main.rs`

同时新增了一篇教程：

- `tutorials/commit/0351-align-cli-schema-tests-with-bundle-lookup-api.md`

具体改动有两类：

1. 增加测试 helper

- `parse_schema_bundle_output(output: &str) -> SchemaBundle`
- `schema_bundle_output_keys(output: &str) -> Vec<String>`

前者负责把 CLI 输出直接还原成 `SchemaBundle`，后者保留顶层 key 集合检查。

2. 把 schema 输出测试切到共享 lookup API

这些测试不再从 `serde_json::Value` 顶层对象里手写 `.get(...)` 分发，而是改成：

- `parsed_bundle.schema("execution_event")`
- `parsed_bundle.object_schema("tool_result")`
- `parsed_bundle.object_schema("session_snapshot")`

这等于把 CLI 测试的顶层 schema 路由权交回 `crates/protocol`。

# 关键知识

## 为什么 CLI 测试也值得去掉手写分发

很多时候人会觉得“测试里复制一点逻辑没关系”。但这里复制的是 **协议入口**，而不是普通工具函数。

如果 `protocol` 已经定义了：

- 哪些是 bundle 顶层 key
- 哪些 key 是 object schema
- 哪些 key 只能走通用 schema lookup

那么 CLI 再在测试里手写 `.get("...")`，本质上就是又维护了一份并行事实来源。这样一来，协议层和消费层就算都“看起来在测”，也可能测的是两份不同的理解。

把消费层测试切回协议 lookup API，才算真正实现“单一事实来源”。

## 什么时候还要保留原始 JSON 检查

这次没有完全抛弃 `serde_json::Value`。`schema_bundle_output_keys(...)` 仍然保留了一个原始 JSON 层检查，用来确认 pretty JSON 输出的顶层 key 集合稳定。

这类检查的价值在于：

- 它验证 CLI 最终字符串输出还能被解析成预期 JSON 对象
- 它验证最终输出没有丢 key 或多 key

也就是说，**结构化契约访问** 和 **最终输出形状检查** 不是互斥关系，而是两层不同的质量门。

# 补充知识

## Rust 里不要返回借用临时 JSON 的 key 引用

这次 helper 一开始如果写成 `Vec<&str>`，就会借用函数内部临时 `serde_json::Value` 里的 key，离开函数后引用立刻失效。

所以这里改成：

- `Vec<String>`

也就是把 key 拷出来，避免制造无意义的生命周期问题。测试代码里这点分配开销完全可以接受，重点是保持 helper 简单稳定。

## 统一入口之后，后面更容易继续收口

现在 `protocol` 负责：

- schema bundle 顶层 key 常量
- lookup API

`cli` 负责：

- 生成输出
- 通过共享 lookup API 验证输出仍然符合协议契约

这意味着下一轮如果继续“大粒度对齐”，更自然的方向会是：

- 继续减少 README / CLI / protocol 三边各自散落的 schema 契约表述
- 让 schema bundle 的可见性守卫更多地复用同一套协议入口

# 验证

本次至少应验证：

```bash
cargo test -p xagents-cli --lib
cargo test
```

# 未覆盖项

这次没有改：

- `crates/protocol` 的 schema 内容本身
- `README.md` 的文字说明
- `runtime / brains / session` 的行为逻辑

本片只是把 `cli` 的 schema 输出测试面对齐到已经存在的 protocol lookup API。
