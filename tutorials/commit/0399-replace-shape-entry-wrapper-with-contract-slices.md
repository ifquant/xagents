# 0399 replace shape entry wrapper with contract slices

这次提交把 `SchemaBundleShape::entries()` 也拿掉了。

这一步其实是前几轮收口的自然延续：

- `SchemaBundleContractEntry::all()` 已经删除
- 全量遍历直接回到 `SCHEMA_BUNDLE_CONTRACT`
- `SchemaBundleShape::entries()` 现在也只是给两段固定 slice 再套一层方法壳

既然 shape 分组本身已经稳定成：

- variant 组就是第一段
- object 组就是后面一段

那继续保留一个 `entries()` 方法，只会把静态分组伪装成动态查询。

所以这次改动把它改成了更直接的两组常量：

- `SCHEMA_BUNDLE_VARIANT_CONTRACT`
- `SCHEMA_BUNDLE_OBJECT_CONTRACT`

然后：

1. 删除 `SchemaBundleShape::entries()`
2. protocol 测试直接改用这两组 slice 常量
3. cli 的 README 守卫也直接改用这两组 slice 常量

这样之后，contract 相关的静态结构分层更统一了：

- 全量：`SCHEMA_BUNDLE_CONTRACT`
- variant 组：`SCHEMA_BUNDLE_VARIANT_CONTRACT`
- object 组：`SCHEMA_BUNDLE_OBJECT_CONTRACT`

不再通过薄包装方法去间接访问这些静态分组。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
