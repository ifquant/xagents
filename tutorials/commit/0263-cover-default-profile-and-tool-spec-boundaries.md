# 0263 覆盖默认 profile 与 tool spec 权限边界

## 背景

前几轮已经把默认 shell 自动批准关掉，并且把 profile 权限一致性校验下沉到了 runtime 执行入口。

继续审查时，主逻辑已经有保护，但测试表达还可以更直接：

- `CapabilityRegistry::validate_profile(...)` 应该明确覆盖 `AgentProfile::coding_default()`。
- checked-in `profiles/coding-default.json` 也应该明确通过 registry 校验。
- tool spec 元数据应该锁住“只有只读工具可以声明 `auto_allowed: true`”。

这些不是新策略，而是把已经确定的安全边界写成更不容易回退的回归测试。

## 本次修改

- 扩展 `capability_registry_validates_builtin_profiles`：
  - 校验 `AgentProfile::coding_default()`。
  - 校验 checked-in `profiles/coding-default.json`。
  - 保留显式 shell opt-in 测试 profile 和 blank domain profile。
- 新增 `tool_specs_only_mark_readonly_tools_auto_allowed`。
- 测试要求：
  - `ReadOnly` 工具可以 `auto_allowed`。
  - `Execute` / `Write` / `Network` 工具不能 `auto_allowed`。

## 取舍

这次不改变任何运行时行为，只增强测试网。

一个小知识点：安全边界不只要测“危险工具被关掉”，还要测规则本身。例如只断言 shell 不自动批准，未来新增另一个 execute tool 时可能漏掉；断言“非只读工具都不能自动批准”会更稳。

## 验证

```bash
cargo test -p xagents-runtime capability_registry_validates_builtin_profiles
cargo test -p xagents-tools tool_specs_only_mark_readonly_tools_auto_allowed
```
