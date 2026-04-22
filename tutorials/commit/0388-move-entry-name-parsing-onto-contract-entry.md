# 0388 move entry name parsing onto contract entry

这次提交把 schema contract 的字符串解析入口继续收口到 `SchemaBundleContractEntry` 本身。

在前面的重构里，`SchemaBundleContractEntry::named(...)` 已经成为“字符串名字 -> contract entry”的入口，但它内部还是先走 `SchemaBundleKey::from_str(...)`，再转回 `key.entry()`。这条路径功能上没问题，但语义上还是绕了一圈：

- 调用方想要的是 contract entry
- 中间却先把字符串降级成 key
- 然后再从 key 回到 entry

既然现在 entry 常量和 contract registry 都已经稳定，这层绕路就没有必要了。

所以这次改动做了两件事：

1. 删除 `SchemaBundleKey::from_str(...)`
2. 让 `SchemaBundleContractEntry::named(...)` 直接按字符串返回对应的 entry 常量

顺手补了一条正向测试，明确锁住：

- `"execution_event"` 会返回 `SchemaBundleContractEntry::EXECUTION_EVENT`
- 其他五个顶层 schema 名字也同理

这样之后，schema contract 的解析层次更干净：

- typed key 路径：`SchemaBundleKey`
- typed entry 路径：`SchemaBundleContractEntry`
- 字符串回退入口：仍然是 `SchemaBundleContractEntry::named(...)`

字符串入口不再借 key 做中转，主语就不会再漂移。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
