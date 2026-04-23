# 0391 remove key shape mirror helper

这次提交把 `SchemaBundleKey::shape()` 这层镜像 helper 删除了。

在最近几轮收口之后，schema bundle contract 的语义边界已经越来越明确：

- `SchemaBundleKey` 负责“哪个 schema”
- `SchemaBundleContractEntry` 负责“这个 schema 在 contract 里的完整条目语义”

而 `shape` 明显属于后一层。因为它真正描述的是：

- 这个 contract entry 是 `oneOf variant` 还是 `object`

这并不是 key 自己独立拥有的语义，而是 entry 的 contract 属性。

之前保留 `SchemaBundleKey::shape()`，本质上只是为了方便从 key 再镜像出一份 shape。但现在这层镜像已经没有实际消费面，只会让 API 看起来像是 key 和 entry 各自都在定义 shape。

所以这次改动很直接：

1. 删除 `SchemaBundleKey::shape()`
2. 协议测试改成只验证：
   - `SchemaBundleKey::... .entry()`
   - `SchemaBundleContractEntry::... .shape()`

这样之后，shape 语义只保留在 entry 层：

- key 可以投影到 entry
- 但 shape 只由 entry 持有

这比继续维持一层无消费面的镜像 helper 更干净。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
