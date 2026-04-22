# 0372-add-schema-bundle-require-entry-helper

这次提交继续沿着 `SchemaBundleContractEntry` 主线做收口，但目标不是更深的 schema 路径，而是把 entry 取用本身规范起来。

前面几轮我们已经把大量 contract 守卫迁到了 entry 语义，所以仓库里开始反复出现同一类样板：

```rust
SchemaBundle::entry("tool_result").expect("tool_result entry")
SchemaBundle::entry("execution_event").expect("execution_event entry")
SchemaBundle::entry("planner_context_packet").expect("planner_context_packet entry")
```

这些写法没有问题，但重复太多之后，会带来两个问题：

1. 每个调用点都在重复“contract entry 必须存在”这层 unwrap 语义
2. 错误信息和写法风格会在不同测试里慢慢漂开

## 这次改了什么

在 `crates/protocol/src/lib.rs` 里新增：

- `SchemaBundle::require_entry(key)`

它的语义很直接：

- 这是一个 contract key
- 如果不存在，就是测试/调用方假设错了，直接 panic

然后把 `protocol` 和 `cli` 里已经迁到 entry 语义的主要测试，统一改成用 `require_entry(...)`，不再手写 `.entry(...).expect(...)`。

## 为什么这片值得单独提交

因为到这个阶段，helper 体系已经足够多了，真正要收口的是“调用入口的统一性”。

如果每个地方都自己写 `.entry(...).expect(...)`，那 contract entry 语义虽然存在，但没有形成一个清晰的默认入口。加上 `require_entry(...)` 之后，调用方表达会更明确：

- 这里不是“可选查找”
- 这里是在消费一个已经被视为稳定存在的 contract key

## 这次验证

最小验证保持三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，`entry(...)` 和 `require_entry(...)` 这种成对接口，分别服务两种不同语义：

- `entry(...)`: 调用方还在做条件判断
- `require_entry(...)`: 调用方已经把它当成 contract 事实

把两者区分开，能让代码读起来更像真实意图，而不是一律先拿 `Option` 再到处 unwrap。

第二，重构后期一个常见收口动作，就是把“重复 unwrap 模式”提升成命名 helper。它看起来小，但很能稳定调用风格。
