# 0386 move key entry dispatch to typed match

这次提交把 `SchemaBundleKey -> SchemaBundleContractEntry` 的派发从运行时扫描，收回成了类型化的 `match`。

之前的 `SchemaBundleKey::entry()` 会去 `SchemaBundleContractEntry::all()` 里线性查找对应 entry。那在早期是合理的，因为 contract registry 还在持续重构；但现在顶层 contract 已经稳定成了 typed key、typed shape、typed entry 常量三层结构，继续保留一次 `all().find(...)` 就只剩过渡成本，没有真实收益。

这次改动做了三件事：

1. 把 `SchemaBundleKey::entry()` 改成 `const fn`，直接按 key 返回对应的 entry 常量。
2. 让 `SchemaBundleKey::shape()` 也跟着变成 `const fn`，沿用这条 typed 派发路径。
3. 把 `SchemaBundleContractEntry::named(...)` 的返回值从 `Option<&'static Self>` 收紧成 `Option<Self>`，因为 entry 现在本身就是可复制的值对象，不需要再伪装成“必须从 registry 借引用”。

这样之后，schema contract 的主路径更清楚了：

- 固定 entry：直接用 `SchemaBundleContractEntry::TOOL_RESULT`
- 固定 key：直接用 `SchemaBundleKey::ToolResult.entry()`
- 字符串回退：`SchemaBundleContractEntry::named("tool_result")`

也就是说，固定语义走 typed 常量，字符串只留给解析入口，不再让 typed 路径也去依赖 contract 表扫描。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
