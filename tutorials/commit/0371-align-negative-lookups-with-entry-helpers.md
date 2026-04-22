# 0371-align-negative-lookups-with-entry-helpers

这次提交继续做的是收掉 schema contract 守卫里最后一类明显的旧风格：负向 lookup 还停留在字符串 key。

前面几轮我们已经把正向访问基本都迁到了 entry helper：

- `variant_schema_for_entry(...)`
- `variant_schema_variants_for_entry(...)`
- `object_schema_for_entry(...)`
- 以及更深的 properties / definitions / enum / type helper

但 `schema_bundle_lookup_helpers_follow_top_level_contract` 里还留着几条负向断言：

```rust
bundle.variant_schema_variants("planner_context_packet").is_none()
bundle.variant_schema("planner_context_packet").is_none()
bundle.object_schema("execution_event").is_none()
```

这些断言本身没问题，但它们和当前已经形成的 entry 主线不一致。

## 这次改了什么

这次没有新增 helper，而是把这几条负向 lookup 也切到 entry 语义：

1. 先拿 `planner_context_packet` 的 contract entry
2. 先拿 `execution_event` 的 contract entry
3. 再分别通过：
   - `variant_schema_for_entry(...)`
   - `variant_schema_variants_for_entry(...)`
   - `object_schema_for_entry(...)`
   做负向断言

也就是说，现在正向和负向 lookup 都站在同一个 contract 入口上了。

## 为什么这片值得单独提交

因为重构到了后半段，最容易被忽略的就是“负向路径”。

如果正向调用都已经走 entry helper，但负向调用还留在 key-based 路径，那么仓库里实际上还是同时存在两套风格。对长期维护来说，这种不彻底会慢慢把调用点拉回去。

这片虽然小，但它把 lookup 守卫补成了真正对称的形状：

- 正向：entry helper
- 负向：entry helper

## 这次验证

最小验证仍然保持三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，负向测试路径也应该跟着主抽象一起迁移。否则你会得到一种“正向是新接口，负向还是旧接口”的半成品状态。

第二，越到重构后半段，越要重视这种小而对称的收尾。因为真正决定代码风格是否稳定下来的，往往不是新增了多少 helper，而是还有没有几处旧风格一直留在核心守卫里。
