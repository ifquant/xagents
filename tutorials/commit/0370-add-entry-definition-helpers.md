# 0370-add-entry-definition-helpers

这次提交继续沿着 `SchemaBundleContractEntry` 主线做收口，不过目标是 object schema 里的 nested definition。

前面几轮已经把这些层级对齐到了 entry helper：

- 顶层 schema object
- object schema type
- object schema properties
- variant schema properties

但 `tool_result` 这类 object schema 的 nested definition 守卫，仍然停留在 key-based：

- `object_schema_definition_properties("tool_result", "ToolError")`
- `object_schema_definition_enum_values("tool_result", "ToolErrorKind")`

这说明 definition 这一层虽然已经有 helper，但还没有和 entry 语义真正对齐。

## 这次改了什么

在 `crates/protocol/src/lib.rs` 里新增了三类 entry 级 definition helper：

- `object_schema_definition_for_entry(...)`
- `object_schema_definition_properties_for_entry(...)`
- `object_schema_definition_enum_values_for_entry(...)`

然后把 `protocol` 和 `cli` 里关于 `tool_result` 的 definition 守卫都切到 entry 语义：

1. 先拿 `tool_result` 的 contract entry
2. 再通过 entry helper 读取 `ToolError` / `ToolErrorKind`

## 为什么这片值得单独提交

因为 schema helper 的一致性，现在已经推进到了“几乎所有 object / variant 守卫都先取 entry”。如果 definition 这一层还继续停在 key-based，就会留下一个明显的不对称缺口。

这片的价值就是补齐这个缺口，让调用方不再需要判断：

- 顶层 object/variant 可以传 entry
- 但 definition 又得退回字符串 key

统一之后，contract 入口就更稳定，也更容易让后续新增测试自然沿着 entry 语义写下去。

## 这次验证

最小验证仍然保持三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，重构中“接口不对称”通常比“缺少接口”更容易长期制造混乱。因为调用者每次都要重新想一遍：这层到底该传 key 还是 entry。

第二，definition 守卫虽然比顶层 schema 更深一层，但它本质上仍然是在验证协议。如果它是协议的一部分，就值得通过同一套 contract entry 语义进入，而不是另开一条旁路。
