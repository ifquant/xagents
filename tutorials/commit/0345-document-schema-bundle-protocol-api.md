# 0345 Document Schema Bundle Protocol API

这次继续做大粒度对齐，但不是再去补 CLI 或 README，而是把协议层自己的 API 入口说明补齐。

前面已经对齐了三层用户可见面：

- `protocol` 测试锁住 schema bundle 契约
- `cli` 测试锁住 pretty-json 和帮助输出
- README 写清楚当前 bundle 的顶层对象和 shape 约定

但真正导出这套契约的代码入口 `SchemaBundle` 和 `export_schema_bundle()` 本身还没有正式文档注释。这样一来，开发者直接读 `crates/protocol/src/lib.rs` 时，还是要反推测试和 README，才能知道：

- 现在 bundle 顶层到底有哪些成员
- `execution_event` 和其他顶层 schema 的 shape 有什么区别
- `xagents-cli schema` 实际消费的是哪一个 API

这次补了两处 doc comment：

1. `SchemaBundle`
   - 写明六个顶层成员
   - 写明 `execution_event` 通过 `oneOf` 导出 variant schema
   - 写明其他顶层成员是 object schema

2. `export_schema_bundle()`
   - 写明它导出的是给 CLI 直接消费的 JSON schema bundle
   - 明确这是 `xagents-cli schema` 的直接数据来源

这片没有改协议结构、CLI 行为或 README 内容，只是把代码入口的自说明补齐，让开发者视角也和前面的对外文档一致。

验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo test
```
