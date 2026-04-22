# 0367-align-variant-lookups-with-entry-helpers

这次提交不是继续新增更深的 schema helper，而是把已经存在的 variant entry helper 真正用到剩余守卫里。

前面几轮我们已经有了这些接口：

- `variant_schema_for_entry(...)`
- `variant_schema_variants_for_entry(...)`
- `variant_schema_properties_for_entry(...)`

但仓库里仍然还有两类测试在走旧路径：

1. `protocol` 的 lookup helper 守卫还在按 `keys_for_shape(...)` 遍历 variant key
2. `cli` 的 schema command output 守卫还在直接写 `"execution_event"`

这说明 helper 虽然有了，但还有调用点没对齐到 entry 语义。

## 这次改了什么

这次把两边剩余的 variant lookup 守卫继续收口：

- `protocol` 的 `schema_bundle_lookup_helpers_follow_top_level_contract` 改成按 `entries_for_shape(VariantOneOf)` 遍历，并直接使用：
  - `variant_schema_for_entry(...)`
  - `variant_schema_variants_for_entry(...)`
- `cli` 的 `schema_command_output_preserves_schema_bundle_contract` 改成先取 `execution_event` 的 contract entry，再用：
  - `schema_object_for_entry(...)`
  - `variant_schema_variants_for_entry(...)`

这样 variant 一侧和前面 object / definition / properties 的主线就更一致了。

## 为什么这片值得单独提交

因为这片解决的不是“缺 helper”，而是“helper 存在但还没成为默认消费路径”。

一个 contract API 如果长期只存在、却不被主要守卫测试使用，后面新的调用点就很容易继续写回旧风格。把剩余显眼调用点切过去，才能让 entry 语义真正变成默认写法。

## 这次验证

最小验证还是三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，重构 helper 时，新增 API 只是前半步；后半步是让关键调用点真正迁过去。否则仓库会同时保留新旧两套风格，久了又会漂回去。

第二，`entries_for_shape(...)` 比 `keys_for_shape(...)` 更适合 contract 守卫测试，因为它把“key + shape”作为同一个事实一起拿出来，减少了调用方自己再拼语义的机会。
