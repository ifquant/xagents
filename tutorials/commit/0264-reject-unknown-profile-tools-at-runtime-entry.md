# 0264 在 runtime 入口拒绝未知 profile 工具

## 背景

前面已经把 profile 权限一致性校验放进了 runtime public API：

- `permission_policy.allowlist` 必须是 `tool_allowlist` 的子集。
- `start_task(...)` 和 `continue_session(...)` 都会在执行前校验。

继续审查时还有一个相邻空洞：`tool_allowlist` 本身没有对照当前 runtime 的工具注册表。也就是说，profile 可以声明一个不存在的工具名。最终执行时 `BasicToolExecutor` 会返回 unknown tool，但这个配置错误应该在任务启动前暴露。

## 本次修改

- `AgentRuntime::validate_execution_profile(...)` 改为实例方法。
- 校验时读取当前 `ToolExecutor::specs()`。
- 若 `tool_allowlist` 包含当前 executor 没有注册的工具，直接报错。
- `start_task(...)` 和 `continue_session(...)` 继续共用同一入口校验。
- 新增两个测试：
  - `runtime_rejects_unknown_tool_allowlist_before_start`
  - `runtime_rejects_unknown_tool_allowlist_before_continue`
- README 同步说明 runtime 会拒绝 profile 中的未知工具名。

## 取舍

这次不把工具注册表硬编码进 core profile schema。原因是不同 runtime 可以挂不同 `ToolExecutor`，所以“这个工具名是否可用”是 runtime 装配问题，不应该由 `AgentProfile::load_from_path(...)` 单独判断。

一个小知识点：profile schema 只保证字段形状正确，不等于当前 runtime 一定支持其中所有能力。能力名校验应靠近具体 capability registry 或 executor registry。

## 验证

```bash
cargo test -p xagents-runtime runtime_rejects_unknown_tool_allowlist
```
