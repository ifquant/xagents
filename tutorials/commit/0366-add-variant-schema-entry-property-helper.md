# 0366-add-variant-schema-entry-property-helper

这次提交继续沿着 `SchemaBundleContractEntry` 主线收口，不过对象从 object schema 切回到了 variant schema。

前面我们已经有：

- `variant_schema_variants(...)`
- `variant_schema_variants_for_entry(...)`
- `variant_schema_properties(...)`

这里还留着一个不对称点：

- variant 的 “variants 列表” 已经能用 entry 访问
- variant 的 “某个 variant 的 properties” 还只能用字符串 key 访问

于是 `protocol` 和 `cli` 里关于 `execution_event` 的测试，仍然要重复写：

```rust
bundle.variant_schema_properties("execution_event", "TaskQueueRecorded")
```

这种写法虽然没错，但它又把调用方拉回了“手写 key”的层级，和前面几轮把顶层 contract 提升成 entry 视角的方向不一致。

## 这次改了什么

在 `crates/protocol/src/lib.rs` 里新增：

- `variant_schema_properties_for_entry(...)`

然后把 `protocol` 的 `execution_event_schema_exposes_planning_and_tool_fields` 测试改成：

1. 先拿 `execution_event` 的 contract entry
2. 再通过 `variant_schema_properties_for_entry(...)` 取具体 variant 的 properties

这让 variant schema 的消费接口，继续和 object schema 那条线保持对称。

## 为什么这片值得单独提交

因为这片虽然很小，但它补齐的是“接口形状的一致性”。

一旦某个 contract 已经被提升成 `SchemaBundleContractEntry`，后续 helper 最好都能优先接受 entry，而不是让调用方在不同 helper 上来回切换：

- 有的地方传 entry
- 有的地方又退回传 key

这种不一致会慢慢让 contract API 变得不好记，也更容易让新调用点继续绕回字符串 key。

## 这次验证

最小验证还是三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，好的 helper 设计不只是“功能有了”，还要看接口是否对称。对称接口能显著降低调用方记忆成本，也能减少“这个 helper 到底该传 key 还是 entry”的来回判断。

第二，测试里先拿 entry 再消费 helper，有个额外好处：如果顶层 key 真的被改名，测试会更早在 contract lookup 那一层失败，而不是在更深的 JSON 导航路径里晚一点才碎掉。
