# 0261 在 runtime 入口执行 profile 权限一致性校验

## 背景

上一轮把 `permission_policy.allowlist` 必须属于 `tool_allowlist` 的规则加到了 `CapabilityRegistry::validate_profile(...)`。

CLI 的 `run` / `continue` 路径会先构建 registry 并调用这个校验，所以命令行入口已经能提前拒绝矛盾 profile。

但 `AgentRuntime::start_task(...)` 和 `AgentRuntime::continue_session(...)` 本身也是公开 API。如果库调用方直接构造 runtime 并传入 profile，就可能绕过 CLI 侧的 registry 校验。即使最终 permission gate 仍会拒绝未启用工具，这类矛盾配置也应该在 runtime 执行入口被拦住。

## 本次修改

- 新增 `AgentRuntime::validate_execution_profile(...)`。
- 在 `start_task(...)` 创建 session 前执行校验。
- 在 `continue_session(...)` 读取旧 session 前执行校验。
- 新增两个回归测试：
  - `runtime_rejects_permission_allowlist_tool_not_enabled_before_start`
  - `runtime_rejects_permission_allowlist_tool_not_enabled_before_continue`
- README 同步说明该规则同时覆盖 CLI profile 构建和 runtime public API。

## 取舍

这次只下沉已经存在的权限一致性规则，不改变 shell 的显式 opt-in 语义，也不重构 `ToolExecutor`。

`BasicToolExecutor` 仍然是低层执行器；真正的授权边界仍在 runtime 的 permission gate 和 profile 校验。这样可以保持当前 trait 边界稳定，同时让公开执行入口不依赖“调用方一定先走 CLI”这个假设。

一个小知识点：安全校验最好贴近真正的边界。CLI 校验能改善命令行体验，但库 API 也需要自己的入口校验，否则同一条规则会因为调用路径不同而变得不可靠。

## 验证

```bash
cargo test -p xagents-runtime runtime_rejects_permission_allowlist_tool_not_enabled
```
