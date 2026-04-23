# 0395 hide contract entry fields

这次提交把 `SchemaBundleContractEntry` 的 `key` / `shape` 两个结构字段收成了私有字段。

前面几轮已经把这条 schema contract 主线逐步收口成了：

- `key_str()`
- `shape()`
- `schema(...)`
- `schema_object(...)`
- `variant_schema_*`
- `object_schema_*`

也就是说，调用方已经不需要再碰 entry 的内部字段了。继续把 `key` 和 `shape` 公开，只会让调用面保留“直接摸内部结构”的退路，削弱前面已经建立好的 API 边界。

所以这次改动非常直接：

1. `SchemaBundleContractEntry.key` 改成私有
2. `SchemaBundleContractEntry.shape` 改成私有

调用方现在只能通过 entry 自己暴露的方法来获取名字、shape 和 schema 相关信息。这让 contract entry 真正从“公开字段 struct”收成了一个稳定的只读语义对象。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
