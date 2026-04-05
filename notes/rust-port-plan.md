# Rust 复刻计划

## 背景

`xagents` 的目标不是只做一个 coding agent，而是构建一个可扩展的多 agents 平台。当前第一阶段的核心任务，是用 Rust 复刻 `Claude Code` 风格的 agent runtime 与 orchestration 骨架，为后续领域 agents 和外脑扩展打基础。

这份计划明确当前参考优先级：

- 第一参考：`/Users/dev/workspace2/agents_research/claude-code-best`
- 第二参考：`/Users/dev/workspace2/agents_research/claw/openclaw`
- 低优先级参考：`/Users/dev/workspace2/agents_research/claw-code`

`claw-code` 已被标记为机器人写的实现，因此可以只作为噪声对照或思路对照，不应主导架构判断。

## 总目标

第一阶段不是“用 Rust 重写一个 CLI 壳”，而是：

- 用 Rust 建立一个可靠的 multi-agent runtime
- 先复刻 `Claude Code` 类系统的核心执行链路
- 让后续 coding agent 与领域 agent 都能复用同一个底层平台
- 从一开始就支持“外挂外脑”的架构方向，而不是后补插件化

## 第一阶段范围

当前阶段只复刻核心骨架，不追求完整产品面。

必须优先覆盖的能力：

- 会话管理
- agent 编排
- tool invocation
- 权限 / 确认流
- 子 agent 生命周期
- 上下文裁剪或压缩
- 可持久化的 session 状态

当前阶段暂不追求：

- 完整 TUI 复刻
- 全命令兼容
- 完整插件市场
- 全量通道能力
- 特定领域 agent 的完整产品化

## 设计原则

### 1. 先做 runtime，再做产品层

Rust 复刻的第一目标是稳定 runtime，而不是先做 UI 或命令表层兼容。

### 2. 先做 typed core，再做灵活扩展

不要把 TypeScript/JavaScript 中大量动态对象和弱约束结构直接照搬到 Rust。优先把核心状态、事件、消息、权限、任务、工具调用建成强类型模型。

### 3. 先做有限多 agent，再做开放扩张

第一版只支持有限、可审计的 agent 角色与编排，不做无限递归 spawn，不做失控式自治。

### 4. 外脑是架构一等公民

外脑不是后续“补一个 adapter”的边角需求。Rust 版底层设计要允许：

- LLM provider 切换
- 搜索 / RAG / 知识库接入
- 外部 API 工具接入
- 垂直领域工作流挂载

### 5. 参考实现只提供启发，不提供最终边界

`claude-code-best` 和 `openclaw` 可以提供 runtime、工具组织、工程结构和操作约束上的启发，但 `xagents` 最终需要形成自己的分层边界。

## 参考实现拆解方法

在真正写 Rust 代码前，先对主要参考实现做结构拆解，输出研究笔记，而不是直接动手移植。

建议按以下五个维度拆解：

- `runtime`
- `agent orchestration`
- `tool system`
- `session / memory`
- `ui / transport`

每个维度只回答这些问题：

- 它解决什么问题
- 公开了哪些核心抽象
- 状态如何流动
- 哪些部分适合 Rust 强类型化
- 哪些部分只是产品外壳，不该优先复刻

输出建议：

- `notes/claude-code-best-breakdown.md`
- `notes/openclaw-breakdown.md`
- `notes/rust-port-architecture.md`

## 建议的 Rust 分层

建议用 workspace + 多 crate 的形式，而不是一开始写成单 crate 巨石。

初始建议目录：

```text
xagents/
├── Cargo.toml
├── crates/
│   ├── core/
│   ├── runtime/
│   ├── tools/
│   ├── brains/
│   ├── session/
│   ├── protocol/
│   └── cli/
└── notes/
```

各层职责建议如下：

### `crates/core`

负责平台最底层抽象：

- `AgentId`
- `TaskId`
- `Message`
- `ToolSpec`
- `ToolCall`
- `PermissionPolicy`
- `Budget`
- `ExecutionEvent`

要求：

- 不依赖 UI
- 不依赖具体模型厂商
- 尽量保持可序列化

### `crates/runtime`

负责实际调度与执行流：

- planner / coordinator / worker lifecycle
- task state machine
- event dispatch
- cancellation / timeout
- approval gate
- retry / escalation

要求：

- 用显式状态机，不要隐藏式 side effects
- 所有关键状态转换都能被测试

### `crates/tools`

负责工具协议与具体工具实现：

- shell
- filesystem
- web
- code search
- future plugin/tool bridges

要求：

- 工具先走统一协议
- 工具结果支持结构化返回
- 错误必须可恢复、可归因、可向上汇报

### `crates/brains`

负责“外脑”层：

- LLM provider adapters
- embedding / reranker
- search or retrieval adapters
- domain-specific external systems

要求：

- 模型能力和领域外脑分开
- 不要把业务领域逻辑写进 runtime

### `crates/session`

负责状态持久化与历史管理：

- session snapshot
- history
- memory compaction
- resumable checkpoints

要求：

- 支持崩溃后恢复
- 支持 bounded history，而不是无限增长

### `crates/protocol`

负责未来多 agent 与外脑通信协议：

- internal event contracts
- agent-to-agent messages
- external brain contracts
- tool schema interchange

### `crates/cli`

负责最小命令入口：

- 启动 runtime
- 输入输出桥接
- 调试命令
- 最小交互壳

CLI 第一阶段只需要可验证，不需要漂亮。

## 最小可运行闭环

第一条必须跑通的链路：

1. 用户输入任务
2. coordinator 接收任务
3. coordinator 选择 worker
4. worker 触发 tool call
5. tool 返回结构化结果
6. coordinator 汇总结果
7. session 写入持久化状态

只有这条链路稳定后，再逐步加：

- critic agent
- sub-agent spawn
- memory compaction
- brain adapters
- richer CLI / TUI

## 建议的首批 agent 角色

第一版只支持以下三类角色：

- `Coordinator`
- `Worker`
- `Critic`

约束：

- 禁止无限递归创建 agent
- 每个 agent 都必须有 budget、timeout、permission scope
- 子 agent 产出必须回流到父级事件流

## 工具系统设计要求

不要把工具层写成随处可调的普通函数集合。先定义稳定协议。

每个工具至少要有：

- `ToolName`
- 输入 schema
- 输出 schema
- 权限级别
- 是否允许自动调用
- 是否支持 streaming
- 错误分类

建议事件模型至少覆盖：

- `ToolCallRequested`
- `ToolCallApproved`
- `ToolCallStarted`
- `ToolCallStdoutChunk`
- `ToolCallCompleted`
- `ToolCallFailed`
- `ToolCallCancelled`

## Session 与 Memory 要求

Rust 版从一开始就要避免“上下文无限堆积”。

需要尽早设计：

- append-only event log
- snapshot + replay
- history truncation policy
- summarization / compaction hooks
- agent-local memory 与 shared memory 的边界

不要等到功能堆起来之后再补 session 结构，否则后面很难稳定。

## 外脑架构要求

`xagents` 最终要支持领域 agents，因此外脑设计必须独立成层。

建议分清三类东西：

### 模型层

- chat completion
- reasoning model
- embedding model
- reranker

### 知识层

- RAG
- 文档检索
- 搜索
- 专业知识库

### 行动层

- 垂直 API
- 工作流执行器
- 外部任务系统
- 第三方业务系统

领域 agent 应被实现为：

- 一组 agent 配置
- 一组权限边界
- 一组外脑组合
- 一组 tool / protocol 绑定

而不是为每个领域复制一套 runtime。

## Rust 技术取向

第一阶段建议优先考虑：

- `tokio` 作为异步 runtime
- `serde` 处理事件和状态序列化
- `thiserror` / `anyhow` 做错误分层
- `tracing` 做事件追踪
- `schemars` 或等价方案处理 schema 导出

实现风格建议：

- 用 enum 表达事件和状态
- 用 trait 表达工具与外脑能力边界
- 用 bounded channels 控制并发
- 避免隐式全局状态
- 尽量让核心对象可测试、可重放、可序列化

## 验证策略

至少分三层验证：

### 单元测试

覆盖：

- 状态机转换
- tool schema 校验
- permission gate
- session snapshot / replay

### 集成测试

覆盖：

- coordinator -> worker -> tool -> merge
- timeout / cancellation
- approval / denial path
- failed tool call recovery

### 金样测试

准备一组 Claude Code 风格任务样本，比较：

- 工具调用链
- 事件流完整性
- session 落盘内容
- 最终结果结构

第一阶段不追求“输出字面完全一致”，追求“结构与行为链路一致”。

## 分阶段执行

### Phase 0: 研究与边界冻结

输出：

- `notes/claude-code-best-breakdown.md`
- `notes/openclaw-breakdown.md`
- `notes/rust-port-architecture.md`
- 本计划文档

完成标准：

- 明确第一阶段不做什么
- 明确 crate 分层
- 明确最小闭环

### Phase 1: Core + Runtime 最小骨架

输出：

- workspace 初始化
- `core` 基础类型
- `runtime` 状态机骨架
- `session` 最小持久化
- `cli` 最小入口

完成标准：

- 能启动一个最小任务
- 能记录事件
- 能写入 session

### Phase 2: Tool Protocol 与基础工具

输出：

- tool trait
- tool schema
- shell / fs / search 类基础工具
- permission gate

完成标准：

- worker 能稳定触发工具调用
- 失败可归因
- 权限流可测试

### Phase 3: 多 Agent 有限编排

输出：

- coordinator / worker / critic
- sub-agent 生命周期
- budget / timeout / cancellation

完成标准：

- 至少支持单层子 agent
- 不出现无界递归

### Phase 4: Session Compaction 与恢复

输出：

- snapshot + replay
- memory compaction hooks
- history policy

完成标准：

- 长会话可裁剪
- 中断后可恢复

### Phase 5: 外脑接入层

输出：

- LLM adapter
- retrieval adapter
- domain brain interface

完成标准：

- 外脑接入不需要修改 runtime 核心
- 可以用配置装配不同 agent 组合

### Phase 6: 领域 Agent 模板化

输出：

- agent profile
- domain agent template
- 权限与外脑装配示例

完成标准：

- 至少一个非 coding 的领域 agent 骨架可运行

## 当前明确不做的事情

- 不优先复刻完整 TUI 体验
- 不优先追求全部命令兼容
- 不把 `openclaw` 的 channel/product surface 直接搬进来
- 不让 `claw-code` 主导架构决定
- 不把领域 agent 和 coding agent 混成一个巨型默认实现

## 最近两步建议

### 下一步 1

先写：

- `notes/claude-code-best-breakdown.md`
- `notes/openclaw-breakdown.md`
- `notes/rust-port-architecture.md`

### 下一步 2

再初始化 Rust workspace：

- 根 `Cargo.toml`
- `crates/core`
- `crates/runtime`
- `crates/session`
- `crates/cli`

只有在 Phase 0 文档收敛后，才开始正式落代码。

## 本文档的使用方式

后续 agent 在 `xagents/` 工作时，应把这份文档当作第一阶段 Rust 复刻的默认执行计划。除非用户明确修改方向，否则：

- 主参考以 `claude-code-best` 为准
- `openclaw` 用于吸收更成熟的工程边界和扩展思路
- `claw-code` 不作为主要架构依据
- 所有 Rust 实现优先服务于 multi-agent runtime，而不是单一 coding CLI 复刻
