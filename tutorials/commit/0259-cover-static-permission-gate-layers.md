# 0259 覆盖 StaticPermissionGate 三层条件

## 背景

前面已经把 shell 默认权限收紧：

- checked-in `coding-default` 不再自动批准 shell
- shell tool spec 不再声明 `auto_allowed`
- shell 执行目录会先 canonicalize

但 runtime 的 `StaticPermissionGate` 本身还主要靠端到端 deny 测试间接覆盖。权限边界应该有更直接的单元测试，避免后续把任意一层条件误删。

## 本次修改

新增四个 runtime 单测：

- `static_permission_gate_requires_tool_allowlist_membership`
- `static_permission_gate_requires_permission_allowlist_membership`
- `static_permission_gate_requires_global_auto_allow`
- `static_permission_gate_allows_only_when_all_policy_layers_match`

这些测试明确锁住当前语义：一个 tool 只有同时满足 `tool_allowlist`、`permission_policy.allowlist` 和 `permission_policy.auto_allow == true`，才会被自动允许。

## 取舍

这次不改运行时逻辑，只补直接测试。端到端测试仍然覆盖真实 task flow；新增单测负责把 permission gate 的布尔条件固定下来。

一个小知识点：安全策略最好拆出直接单测。端到端测试能证明某条路径会拒绝，但很难说明拒绝来自哪一层条件。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime static_permission_gate
cargo test -p xagents-runtime
```
