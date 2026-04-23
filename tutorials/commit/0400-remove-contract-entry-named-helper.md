# 0400 remove contract entry named helper

这次提交把 `SchemaBundleContractEntry::named(...)` 删掉了。

这一步在当前阶段已经比较自然了，因为这条 schema contract 主线经过前面几轮收口之后：

- 真实注册表是 `SCHEMA_BUNDLE_CONTRACT`
- 形状分组是 `SCHEMA_BUNDLE_VARIANT_CONTRACT` / `SCHEMA_BUNDLE_OBJECT_CONTRACT`
- 固定条目直接用 `SchemaBundleContractEntry::*`

`named(...)` 已经不再承担真实主路径职责了。它最后只剩协议层测试在用，而它做的事情其实非常直白：

- 从 `SCHEMA_BUNDLE_CONTRACT` 里按名字找一项

既然如此，再保留一个公开 helper 并没有新增语义，只是在 API 面上多留了一层薄包装。

所以这次改动做了两件事：

1. 删除 `SchemaBundleContractEntry::named(...)`
2. 协议测试里把这类查找改成显式的本地 helper：直接从 `SCHEMA_BUNDLE_CONTRACT` 遍历查找

这样之后，公开 contract API 只保留真正需要复用的能力；测试自己需要名字查找时，就显式表达“这是在遍历 contract 表”，而不是再借一个已经退出主路径的公共方法。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
