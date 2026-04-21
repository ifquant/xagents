# 0260 校验 permission allowlist 是 tool allowlist 子集

## 背景

`StaticPermissionGate` 执行时已经要求一个工具同时满足：

- 出现在 `tool_allowlist`
- 出现在 `permission_policy.allowlist`
- `permission_policy.auto_allow == true`

上一轮已经用直接单测锁住了这三个条件。但 profile 装载阶段还没有提前校验 `permission_policy.allowlist` 和 `tool_allowlist` 的关系。

如果一个 profile 把 `shell` 放进 `permission_policy.allowlist`，却没有放进 `tool_allowlist`，运行时最终仍会拒绝它。但这种配置本身是矛盾的，应该在 profile validation 阶段尽早报错。

## 本次修改

- `CapabilityRegistry::validate_profile(...)` 增加权限一致性检查。
- 要求 `permission_policy.allowlist` 必须是 `tool_allowlist` 的子集。
- 新增 `capability_registry_rejects_permission_allowlist_tools_not_enabled`，覆盖矛盾 profile。
- README 同步说明 profile 校验规则。

## 取舍

这次不改变 `StaticPermissionGate` 的执行语义，只把明显矛盾的 profile 提前拒绝。

一个小知识点：配置校验和运行时拒绝不是重复工作。配置校验负责让错误更早、更可解释；运行时 gate 负责真正执行前的最后一道边界。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime capability_registry_rejects_permission_allowlist_tools_not_enabled
cargo test -p xagents-runtime capability_registry
cargo test -p xagents-runtime
cargo clippy -p xagents-runtime --all-targets --all-features -- -D warnings
```
