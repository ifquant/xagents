# 0387 align entry name access with contract entry

这次提交继续收口 schema bundle contract 的主语边界：既然调用方手里已经拿到了 `SchemaBundleContractEntry`，就不应该再越过它去写 `entry.key.as_str()`。

这种写法的问题不在于功能错，而在于主语漂移。调用方名义上在消费 “contract entry”，但真正取名字时又退回到了内部字段 `key`。时间一长，`entry` 就会沦为一个松散的包裹层，而不是稳定的一等 contract 对象。

这次改动很小，但方向明确：

- protocol 侧的 schema contract 测试，改成统一使用 `entry.key_str()`
- cli 侧的 pretty-json / README contract 守卫，也统一使用 `entry.key_str()`

这样之后，调用方如果要拿 entry 的名字，就明确走 entry 自己暴露的接口；只有在真的处理 typed key 语义时，才下沉到 `SchemaBundleKey`。

可以把这理解成一个简单规则：

- 你有 `SchemaBundleKey`，就用 key 的 API
- 你有 `SchemaBundleContractEntry`，就优先用 entry 的 API

这能让 typed contract 的层次更清楚，也减少后续继续把 helper 往 entry 上收口时的重复改动。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
