# 0393 remove contract entry all wrapper

这次提交把 `SchemaBundleContractEntry::all()` 这层薄包装删掉了。

到当前这轮为止，schema bundle contract 的静态结构已经很清楚：

- 顶层常量表就是 `SCHEMA_BUNDLE_CONTRACT`
- shape 分组直接从这个常量表切 slice
- 固定 entry 直接用 `SchemaBundleContractEntry::*`

在这种结构下，`SchemaBundleContractEntry::all()` 已经没有额外语义。它只是把：

- `SCHEMA_BUNDLE_CONTRACT`

再包装成一个返回切片的 helper。继续保留它，只会让调用面在“静态常量表”和“伪装成动态查询的 helper”之间来回摆动。

所以这次改动很直接：

1. 删除 `SchemaBundleContractEntry::all()`
2. protocol 测试里所有全量 contract 遍历都直接改用 `SCHEMA_BUNDLE_CONTRACT`
3. cli 里的 schema output / README 守卫也同步改成直接遍历 `SCHEMA_BUNDLE_CONTRACT`

这样之后，contract registry 的层次更一致：

- 要全量遍历，就直接遍历常量表
- 要分组遍历，就走 `SchemaBundleShape::entries()`
- 要固定条目，就走 `SchemaBundleContractEntry::*`

不再保留一个“全量遍历但看起来像查询 API”的中间层。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
