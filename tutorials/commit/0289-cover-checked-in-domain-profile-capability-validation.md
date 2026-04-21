# 0289 覆盖 checked-in domain profile 的能力校验

## 背景

上一轮已经在 core 里锁住：

- `profiles/coding-default.json` 等于 `AgentProfile::coding_default()`
- `profiles/domain-blank.json` 等于 `AgentProfile::blank_domain("domain-blank")`

runtime 侧已有 `capability_registry_validates_builtin_profiles`，但只加载了 checked-in `coding-default`，没有直接加载 checked-in `domain-blank.json`。这会留下一个小缺口：domain profile 虽然和构造器一致，但 checked-in JSON 没有直接经过 runtime capability registry。

## 本次修改

- 在 `capability_registry_validates_builtin_profiles` 中加载 `profiles/domain-blank.json`。
- 断言 checked-in domain profile 能通过 `CapabilityRegistry::with_builtins().validate_profile(...)`。

## 设计原则

profile 的验证链应该覆盖真实会发布的 JSON 文件，而不只覆盖 Rust 构造器。这样可以同时锁住三层：

- core 构造器
- checked-in JSON
- runtime capability registry

这次不改变 runtime 行为，只补齐测试覆盖。

## 验证

```bash
cargo test -p xagents-runtime capability_registry_validates_builtin_profiles
```
