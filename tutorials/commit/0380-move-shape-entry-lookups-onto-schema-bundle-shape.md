# 0380: 把 shape 分组 lookup 收回到 `SchemaBundleShape`

这次继续沿着 typed schema contract 做收口。

上一片已经把：

- `SchemaBundle::entry(SchemaBundleKey::...)`

收回到了：

- `SchemaBundleKey::entry()`

这一轮处理的是 shape 分组的同类问题。

## 原来的重复桥接

前面虽然已经有 typed `SchemaBundleShape`，但调用面取某个分组的 contract entry 时，还要写：

- `SchemaBundle::entries_for_shape(SchemaBundleShape::VariantOneOf)`
- `SchemaBundle::entries_for_shape(SchemaBundleShape::Object)`

这说明“按 shape 分组取 entry”这件事，语义主语还是落在 `SchemaBundle` 上，而不是 shape 自己。

## 这次改了什么

在 [crates/protocol/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/protocol/src/lib.rs) 上给 `SchemaBundleShape` 增加：

- `entries()`

这样调用面可以直接写：

- `SchemaBundleShape::VariantOneOf.entries()`
- `SchemaBundleShape::Object.entries()`

同时删掉旧的：

- `SchemaBundle::entries_for_shape(...)`

## 为什么这样更顺

因为现在 contract 访问主语已经比较一致了：

- 顶层 key 的定位主语是 `SchemaBundleKey`
- shape 分组的定位主语是 `SchemaBundleShape`
- bundle 本身负责真正的 schema 数据访问

也就是说：

- “我是谁”交给 key / shape
- “我对应哪组 contract entry”也交给 key / shape
- “我在 bundle 里对应什么 schema 值”交给 `SchemaBundle`

这层分工比之前更清楚。

## 影响范围

这片只同步了两块消费面：

1. `protocol` 自己的 shape-contract 测试
2. `cli` 的 README shape 守卫

两边都切成了 `SchemaBundleShape::... .entries()`。

## 这片的价值

这不是功能增强，而是 contract API 的继续对齐。

前面已经把 key lookup 从 bundle 上拿走了，如果 shape lookup 还继续停在 bundle 上，整个 API 会保持一种半收口状态。现在把它一起拉平，typed contract 主语就更对称了。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
