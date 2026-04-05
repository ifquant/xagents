# openclaw 拆解

## 目标

`openclaw` 在 `xagents` Rust 计划中的角色不是“主要复刻目标”，而是“工程边界参考”。重点吸收协议、agent/session 身份、权限、扩展分层这些长期有效的工程结构。

## 值得吸收的部分

### 协议边界

- `apps/macos/Sources/OpenClawProtocol/GatewayModels.swift` 说明它把 agent、session、spawn、permissions 这些概念沉淀成跨端协议
- 对 `xagents` 来说，最有价值的是先把核心事件和会话边界做成稳定协议，而不是把逻辑锁在 CLI 内部

Rust 版对应：

- `protocol` crate 单独存在
- event schema、session snapshot schema、tool schema 单独导出

### Agent / Session Identity

- `openclaw` 的 agentId、sessionId、sessionKey、spawnedBy 等字段说明多 agent 系统必须一开始就认真定义身份与父子关系

Rust 版对应：

- `AgentId`、`SessionId`、`TaskId` 作为强类型
- `AgentSpawned` 事件必须携带 `spawned_by` 和 `depth`

### 权限和扩展边界

- `openclaw` 的插件、通道、权限、host-env policy 反复强调边界和约束
- 这说明 `xagents` 不应该把工具和外脑随意挂进 runtime

Rust 版对应：

- `PermissionGate`
- `ToolPermissionLevel`
- `BrainProvider` 分层
- `AgentProfile` 中的 allowlist 和 timeout / budget

## 不吸收的部分

- 多通道产品面
- 移动端 / 桌面端 UI
- gateway 作为产品外壳的具体组织
- channel integration 生态

这些对 `xagents` Phase 1 没有直接价值，吸收它们只会让范围膨胀。

## 对 `xagents` 的结论

`openclaw` 贡献的是：

- 协议思维
- 身份边界
- 扩展边界
- 权限边界

它不应该决定 `xagents` 的第一阶段功能面，但应该影响 Rust crate 划分和公共接口设计。
