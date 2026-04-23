# 0394 remove schema bundle key layer

这次提交把 `SchemaBundleKey` 这一整层从 schema contract 主路径里拿掉了。

前几轮连续收口之后，实际代码结构已经变成这样：

- 固定条目直接用 `SchemaBundleContractEntry::*`
- shape 分组直接用 `SchemaBundleShape::entries()`
- 字符串名字解析直接用 `SchemaBundleContractEntry::named(...)`
- 全量遍历直接用 `SCHEMA_BUNDLE_CONTRACT`

也就是说，`SchemaBundleKey` 已经不再承担真实主路径职责了。它只剩下两件事：

1. 保存一份 key 名字
2. 按 key 把 bundle 分发到对应 schema value

这两件事完全可以收回到 `SchemaBundleContractEntry` 本身。继续保留 `SchemaBundleKey`，只是在 contract entry 和真实 schema dispatch 之间多维持一层无用中介。

所以这次改动直接做了这件事：

1. 删除 `SchemaBundleKey`
2. `SchemaBundleContractEntry` 的 `key` 字段改成直接持有 `&'static str`
3. `SchemaBundleContractEntry::schema(...)` 直接按自己的 key 字符串分发到 bundle 对应字段

这样之后，schema contract 相关的主语就彻底收齐了：

- 名字在 entry 上
- shape 在 entry 上
- schema dispatch 也在 entry 上

从代码结构上看，`SchemaBundleContractEntry` 现在不再是“包了一层 key 的容器”，而是真正的一等 contract 节点。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
