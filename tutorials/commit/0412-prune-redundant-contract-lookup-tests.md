# 0412 Prune Redundant Contract Lookup Tests

本次提交没有改 schema bundle 的运行时行为，只是继续把 `crates/protocol` 里的重复 contract 测试面收掉。

## 为什么做这片

前几轮已经把 lookup helper 一层层拿掉了：

- `contract_entry_named(...)`
- `contract_entry(...)`

现在测试主路径已经直接围绕：

- `SCHEMA_BUNDLE_CONTRACT`
- shape 过滤
- schema field / schema shape 断言

在这个阶段，原来那条 `schema_bundle_contract_lookup_returns_expected_entries` 测试就变得很冗余了。它只是重复证明：

- `"execution_event"` 能在总表里找到第 0 项
- `"planner_context_packet"` 能在总表里找到第 1 项
- ...

但这些事实已经被别的测试侧面覆盖了：

- top-level key 集合
- shape contract
- 具体字段守卫

继续单独保留这一整段“逐项按名字找回自己”的测试，只会增加噪音。

## 改了什么

### 1. 删除冗余的正向 lookup 测试

从 `crates/protocol/src/lib.rs` 删除：

```rust
schema_bundle_contract_lookup_returns_expected_entries
```

这条测试没有新的行为覆盖，只是在重复证明总表和 key 字符串之间的一一映射。

### 2. 负向 lookup 断言只保留一处

之前 `missing_schema` 的负向断言在两条测试里各出现一次。现在只保留在：

```rust
schema_bundle_lookup_helpers_follow_top_level_contract
```

因为这条测试本来就在验证 lookup 边界，最适合承载“不存在的 key 返回空”这个负向事实。

而 `schema_bundle_shape_contract_matches_top_level_keys` 现在重新聚焦为：

- variant/object 分组
- shape 谓词

不再顺手塞一条 lookup 失败断言进去。

## 结果

这片之后，protocol 的 contract 测试信号更集中：

- lookup 行为只在真正验证 lookup 的测试里断言
- shape 测试只管 shape
- 不再保留一整条重复的名字映射测试

这能让后面的 schema contract 收口更容易判断“还有没有真的独立覆盖面”，而不是被重复断言干扰。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

测试并不是越多越好。  
如果两条测试断言的是同一份事实，只是换一种说法重复一遍，那么长期来看它们更可能带来：

1. 维护噪音
2. 修改时的重复同步
3. 对真正覆盖面的误判

在收口阶段，删掉重复测试和删掉重复 helper 一样重要。
