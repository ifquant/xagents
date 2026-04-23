# 0392 remove key entry mirror helper

这次提交把 `SchemaBundleKey::entry()` 这层镜像 helper 删除了。

到这一轮为止，schema bundle contract 的主路径已经比较明确：

- `SchemaBundleKey` 负责“顶层 schema 的名字和直接 schema value 分发”
- `SchemaBundleContractEntry` 负责“contract 条目本身的名字、shape、group 和 schema 消费语义”

在这个分层下，`key -> entry` 已经不再是必要主路径。因为：

1. 固定 contract 条目现在直接用 `SchemaBundleContractEntry::*`
2. shape 分组直接走 `SchemaBundleShape::entries()`
3. 字符串名字解析直接走 `SchemaBundleContractEntry::named(...)`

也就是说，调用方已经没有必要先拿一个 `SchemaBundleKey`，再把它投影回 `SchemaBundleContractEntry`。

所以这次改动很直接：

- 删除 `SchemaBundleKey::entry()`
- 协议测试不再验证 `key.entry()`，只保留 entry 层的 shape/contract 断言

这样之后，`SchemaBundleKey` 留下来的职责更单纯：

- `as_str()`
- `schema(&bundle)`

而 contract 语义则继续集中在 `SchemaBundleContractEntry` 这一层，不再维持一条没有真实消费面的 key 镜像通路。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
