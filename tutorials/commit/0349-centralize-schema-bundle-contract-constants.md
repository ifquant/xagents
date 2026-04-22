# 0349 Centralize Schema Bundle Contract Constants

这次继续做大粒度对齐，但目标不是再补一个新断言，而是把已经在多处重复出现的 schema bundle 顶层契约收成单一事实来源。

到这一轮之前，下面这些地方都各自写了一遍相同的顶层 key / shape 字面量：

- `protocol` 测试
- `cli` schema pretty-json 测试
- `cli` README 契约守卫测试
- `cli` schema 命令输出测试

这样虽然覆盖面广，但后续一旦真的要调整 schema bundle 顶层结构，就会出现一个典型问题：同一批 key 需要在很多处手工同步，任何一处漏改都会产生噪音回归。

这次把它收成两组 `protocol` 常量：

- `SCHEMA_BUNDLE_TOP_LEVEL_KEYS`
- `SCHEMA_BUNDLE_OBJECT_SCHEMA_KEYS`

然后让 `cli` 测试直接复用这些常量，而不是继续自己维护一份字面量列表。这样做的意义不是“少写几行”，而是把顶层契约真正收回到协议层：

- `protocol` 负责定义当前 bundle 的顶层成员
- `cli` 负责消费这个定义并验证展示层没有漂

这样以后如果 schema bundle 顶层真的变化了：

1. 先改 `protocol` 常量和导出逻辑
2. 再看 `cli` / README 守卫是否按预期跟着变化

不会再出现多份手写列表彼此慢慢漂开的情况。

这片主改动在 `crates/cli/src/main.rs` 和 `crates/protocol/src/lib.rs`，属于跨 crate 的契约收拢；没有改 runtime、planner、session 或 README 内容。

验证命令：

```bash
cargo test -p xagents-cli readme_documents_current_schema_bundle_contract
cargo fmt --check
cargo test
```
