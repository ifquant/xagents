# 0379: 把 entry lookup 主语收回到 `SchemaBundleKey`

这次继续沿着 typed schema contract 往前收。

上一片引入 `SchemaBundleKey` 后，调用面已经不再到处写裸字符串，但还保留着一种重复桥接：

- `SchemaBundle::entry(SchemaBundleKey::ToolResult)`

它虽然已经是 typed 的，但语义主语还是有点别扭，因为“谁在找 entry”这件事其实是 key 自己最清楚。

## 这次改了什么

在 [crates/protocol/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/protocol/src/lib.rs) 上给 `SchemaBundleKey` 增加了两个方法：

- `entry()`
- `shape()`

这样调用面可以直接写：

- `SchemaBundleKey::ToolResult.entry()`
- `SchemaBundleKey::ExecutionEvent.shape()`

而不再反复写：

- `SchemaBundle::entry(SchemaBundleKey::ToolResult)`
- `SchemaBundle::entry(SchemaBundleKey::ExecutionEvent).shape`

## 为什么这片值得单独收

因为 typed key 落地后，真正的下一步不是继续在测试里换写法，而是把“lookup 的归属”也收口。

这里有个很实际的判断标准：

- 如果调用方手里已经拿的是 key
- 那么再让它回到 `SchemaBundle` 上做一次 `entry(...)`

这层桥接就已经偏薄了。

把它收回到 `SchemaBundleKey` 上之后，调用语义会更顺：

- key 负责定位自己的 contract entry
- entry 再负责提供 shape 和 schema 消费路径

## 影响范围

这片只改了两类地方：

1. `protocol` 自己的 contract 测试
2. `cli` 的 schema / README 守卫

它们都统一切成了：

- `SchemaBundleKey::... .entry()`

同时，少量只想检查 shape 的断言，也切成了：

- `SchemaBundleKey::... .shape()`

## 为什么不删 `SchemaBundle::entry(...)`

因为底层 lookup 实现仍然适合留在 `SchemaBundle` 里，`SchemaBundleKey::entry()` 只是把主调用语义收口到更合适的主语上。

也就是说，这次做的是：

- 保留底层实现
- 改变主路径入口

这是比较稳的收口方式。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
