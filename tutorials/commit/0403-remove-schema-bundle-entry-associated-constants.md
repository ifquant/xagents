# 0403 Remove Schema Bundle Entry Associated Constants

本次提交移除了 `SchemaBundleContractEntry` 上那六个关联常量：

- `EXECUTION_EVENT`
- `PLANNER_CONTEXT_PACKET`
- `SESSION_COMPACTION`
- `SESSION_SNAPSHOT`
- `TOOL_CALL`
- `TOOL_RESULT`

## 为什么继续做这片

前一轮已经把：

- `SCHEMA_BUNDLE_VARIANT_CONTRACT`
- `SCHEMA_BUNDLE_OBJECT_CONTRACT`

两张 shape 子表去掉了，只保留 `SCHEMA_BUNDLE_CONTRACT` 作为总注册表。

那接下来还剩下一层“名字镜像”：

```rust
SchemaBundleContractEntry::EXECUTION_EVENT
SchemaBundleContractEntry::TOOL_RESULT
```

这些常量本质上仍然只是：

- 从总表按固定下标取一个 entry
- 再给它一个更短的名字

它们没有带来新的契约语义，只是继续把“固定 entry 列表”复制成第二种入口。

既然目标是让 schema contract 只围绕总表收口，那这层命名镜像也应该拿掉。

## 改了什么

### 1. 删除六个关联常量

从 `crates/protocol/src/lib.rs` 的 `impl SchemaBundleContractEntry` 中删除六个 `pub const`。

这样 `SchemaBundleContractEntry` 现在负责的是：

- 暴露 entry 自身能力
- 不再负责“预注册一组命名实例”

也就是说，类型本身不再承载 registry 语义，registry 只留在 `SCHEMA_BUNDLE_CONTRACT`。

### 2. protocol 测试统一改成按名字从总表取 entry

在 protocol 测试模块里增加：

```rust
fn contract_entry(key: &str) -> SchemaBundleContractEntry
```

它只是：

1. 从 `SCHEMA_BUNDLE_CONTRACT` 查找
2. 找不到就 `expect`

然后所有之前用关联常量的断言，都切成：

- `contract_entry("execution_event")`
- `contract_entry("tool_result")`

这样测试表达仍然清楚，但入口已经完全回到总 contract 表。

### 3. cli 测试同步切到同一路径

`crates/cli/src/main.rs` 里的 schema pretty-json 守卫之前也用了这些关联常量。现在也统一为本地：

```rust
fn contract_entry(key: &str) -> SchemaBundleContractEntry
```

然后通过字符串 key 从 `SCHEMA_BUNDLE_CONTRACT` 取 entry。

## 结果

这片之后，schema contract 的分层更干净了：

- `SCHEMA_BUNDLE_CONTRACT` 是唯一 registry
- `SchemaBundleContractEntry` 只描述 entry 行为，不再挂载命名镜像实例
- `protocol` 和 `cli` 的守卫都用同一种 lookup 方式

这能减少后续继续收口时的“固定入口分叉”，也让 contract 结构更符合真实 ownership。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

当一个类型既承担“条目行为”，又承担“全局注册表镜像”时，API 往往会变得有点混。

更稳的拆法通常是：

- registry 负责“有哪些条目”
- entry 类型负责“单个条目能做什么”

只要这两个角色分清楚，后面的删减和演进就会简单很多。
