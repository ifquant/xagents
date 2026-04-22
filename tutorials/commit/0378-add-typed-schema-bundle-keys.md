# 0378: 给 schema bundle 顶层 contract 引入 typed key

这次继续做 schema contract 的大粒度收口。

上一片已经把 `SchemaBundle` 的访问模型压成 entry-only，但还有一个残留问题：

- helper 不再靠 string key 访问了
- 调用面却还在大量写 `SchemaBundle::require_entry("tool_result")`

也就是说，contract 的“访问入口”已经 typed 了，但 contract 的“命名主语”还停留在裸字符串。

## 这次改了什么

在 [crates/protocol/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/protocol/src/lib.rs) 里新增：

- `SchemaBundleKey`

它把六个顶层 schema key 提升成显式枚举：

- `ExecutionEvent`
- `PlannerContextPacket`
- `SessionCompaction`
- `SessionSnapshot`
- `ToolCall`
- `ToolResult`

同时提供：

- `as_str()`
- `from_str()`

这样协议层既保留了对 JSON 字段名的稳定映射，也给调用面一个不再依赖字面量字符串的 typed 主语。

## contract entry 也跟着变 typed 了

`SchemaBundleContractEntry` 原来是：

- `key: &'static str`

现在改成：

- `key: SchemaBundleKey`

这一步很关键，因为它意味着 contract entry 不再只是“字符串 + shape”的打包，而是“typed key + shape”的打包。

于是很多逻辑都自然简化了：

- `schema_for_entry(...)` 直接 `match SchemaBundleKey`
- 测试里显示 key 时再调用 `entry.key.as_str()`
- 调用面取指定 contract entry 时改成 `SchemaBundle::entry(SchemaBundleKey::ToolResult)`

## 为什么还保留 `entry_named(...)`

因为负向路径和外部字符串输入还是存在的，例如：

- 测试需要验证不存在的 key
- 未来如果有用户输入或外部配置，也可能先拿到字符串

所以这次不是完全禁止字符串，而是把字符串入口明确压缩到“名字解析”这一层：

- typed 主路径：`entry(SchemaBundleKey::...)`
- 字符串回退路径：`entry_named("...")`

这样边界更清楚。

## `cli` 也一起吃这层类型

[crates/cli/src/main.rs](/Users/dev/workspace2/agents_research/xagents/crates/cli/src/main.rs) 里的 schema 守卫这次也一起切到了 typed key：

- `SchemaBundle::entry(SchemaBundleKey::ToolResult)`
- `entry.key.as_str()`

这样 `protocol` 和 `cli` 就不再各自维护一堆重复的顶层 key 字面量。

## 这片值不值得单独做

值得。

因为它解决的不是“少打几个字符串”这种表面问题，而是把 schema bundle 顶层 contract 的命名也提升成类型层。后面如果还要继续扩 schema contract metadata，typed key 会比散落的 string literal 更稳。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
