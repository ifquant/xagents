# 0410 Remove Optional Contract Entry Lookup Wrapper

本次提交移除了 protocol 测试里的 `contract_entry_named(...)`，只保留 `contract_entry(...)` 这一条强约束入口。

## 为什么做这片

当前 schema contract 测试里有两种查找方式：

- `contract_entry_named(...) -> Option<_>`
- `contract_entry(...) -> SchemaBundleContractEntry`

但实际使用下来，`contract_entry_named(...)` 已经没有独立价值了：

- 正向路径里，调用方最终还是要拿到确定存在的 entry
- 负向路径里，只是偶尔断言一次“不存在”

这就使得 `contract_entry_named(...)` 退化成一个只为了“先返回 `Option` 再断言”的薄包装。

既然这条线一直在删掉这种中转层，这次就把它一起拿掉。

## 改了什么

### 1. 删除 `contract_entry_named(...)`

从 `crates/protocol/src/lib.rs` 的测试模块里删除：

```rust
fn contract_entry_named(key: &str) -> Option<SchemaBundleContractEntry>
```

现在确定存在的 entry 统一走：

```rust
contract_entry("...")
```

它直接从 `SCHEMA_BUNDLE_CONTRACT` 查找并 `expect(...)`。

### 2. 负向断言直接回到总 contract 表

以前负向断言是：

```rust
assert_eq!(contract_entry_named("missing_schema"), None);
```

现在改成直接对总表做查找：

```rust
assert_eq!(
    SCHEMA_BUNDLE_CONTRACT
        .iter()
        .copied()
        .find(|entry| entry.key_str() == "missing_schema"),
    None
);
```

这样能更明确地表达：这里测试的是“总 contract 表里没有这个 key”，而不是某个包装函数的行为。

### 3. 正向查找测试也改成直接验证总表查找

原来的测试名和断言都围绕 `contract_entry_named(...)`。现在改成直接验证：

- `SCHEMA_BUNDLE_CONTRACT` 上的查找结果
- 是否对应预期 entry

这让测试对象重新回到唯一事实源本身。

## 结果

这片之后，protocol 测试里的 lookup 分层更简单：

- `contract_entry(...)` 负责“确定应该存在”的取值
- 负向和显式查找校验直接面向 `SCHEMA_BUNDLE_CONTRACT`

不再保留一个只为了返回 `Option` 的额外查找包装。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

当一个 helper 的唯一作用是“把一次集合查找包成 `Option` 返回”，但调用方很少真正复用这层 `Option` 语义时，它通常就不值得独立存在。

更好的做法往往是：

- 成功路径保留一个强约束 helper
- 失败路径直接对事实源写显式断言

这样层次更清楚，测试也更贴近真实依赖。
