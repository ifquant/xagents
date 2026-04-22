# 背景

前几片已经把 schema bundle 的顶层契约逐步补成了协议层 API：

- `shape(key)`
- `variant_schema(...)`
- `object_schema(...)`
- `variant_schema_properties(...)`

但还有一个重复点没有完全消掉：虽然 `protocol` 已经定义了三组常量，

- `SCHEMA_BUNDLE_TOP_LEVEL_KEYS`
- `SCHEMA_BUNDLE_VARIANT_SCHEMA_KEYS`
- `SCHEMA_BUNDLE_OBJECT_SCHEMA_KEYS`

消费侧依然经常直接抓这些常量数组来循环，而不是走统一的 `SchemaBundle` 入口。

这会带来一个小但真实的问题：调用方虽然没有再自己写字符串列表，但它还是在“知道应该抓哪组常量”，而不是“向协议对象请求这组 key”。

# 主要目标

这次的目标是把 key-group 访问本身也提升成 `SchemaBundle` API：

- 新增 `SchemaBundle::top_level_keys()`
- 新增 `SchemaBundle::keys_for_shape(shape)`

然后让 `protocol` 和 `cli` 里的主要循环、输出断言、README 守卫都尽量走这层 API，而不是直接依赖常量数组。

# 改动概览

本次改了两个源码文件：

- `crates/protocol/src/lib.rs`
- `crates/cli/src/main.rs`

并新增教程：

- `tutorials/commit/0357-add-schema-bundle-key-group-accessors.md`

## `crates/protocol`

新增两个 accessor：

1. `SchemaBundle::top_level_keys()`
2. `SchemaBundle::keys_for_shape(shape)`

随后协议层自己的实现和测试也同步切过去：

- `shape(key)` 现在基于 `keys_for_shape(...)` 分类
- 多个协议测试不再直接循环常量，而是从 `SchemaBundle` 拿 key group
- `schema_for!(SchemaBundle)` 的 properties / required 守卫也改成和 `top_level_keys()` 对齐

这样做的意义是：协议层不仅保存常量，还正式提供“如何取这组 key”的统一入口。

## `crates/cli`

CLI 这边几类消费也同步切过去：

- schema output 顶层 key 顺序断言
- top-level schema 遍历
- README 守卫里的 top-level / variant / object 成员检查

也就是说，CLI 现在不只是在消费 `SchemaBundle` 的 shape/schema helper，连 key-group 本身也尽量从 `SchemaBundle` 请求。

# 关键知识

## “有常量”不等于“已经有统一入口”

很多工程会认为：只要把字符串抽成常量，重复问题就解决了。

其实不完全是。

因为如果调用方还要自己决定：

- 该抓哪组常量
- 该用哪个数组表达哪类契约

那协议知识仍然有一部分散落在调用方脑子里。

把访问动作也收成 API，才更接近真正的“单一事实来源”。

## accessor 的价值在于降低未来重构面

如果以后 `SchemaBundle` 的 key group 表示方式真的要调整，例如：

- 改成 slice 常量组合
- 改成静态元数据表派生
- 改成更高层 contract struct

那么调用方只要继续走 `top_level_keys()` / `keys_for_shape()`，大概率不用跟着改。而如果调用方全都直接抓常量数组，重构面就会更散。

# 补充知识

## accessor 和常量可以并存

这次并没有删除原有常量。原因是两者职责不同：

- 常量适合做协议事实定义和少量低层断言
- accessor 适合做统一消费入口

也就是说，常量仍然是底层事实来源，但更鼓励上层代码通过 `SchemaBundle` 方法访问这些事实。

## 文档守卫也值得走协议 accessor

这次 README 守卫也从直接抓常量，改成更多走：

- `SchemaBundle::top_level_keys()`
- `SchemaBundle::keys_for_shape(...)`

这件事看起来像测试小修，但它的价值在于让“文档层”和“协议层”之间也共享同一套访问接口，而不是只共享底层数组名。

# 验证

本次至少应验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

# 未覆盖项

这次没有改：

- schema bundle 的实际导出内容
- README 文案本身
- `runtime / brains / session` 的行为逻辑

本片只是在 `protocol` 和 `cli` 两层，把 key-group 访问也进一步收口成统一 API。
