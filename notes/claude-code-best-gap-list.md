# `xagents` vs `claude-code-best` Gap List

## 审计目标

这份 gap list 的目标不是证明 `xagents` “还差很多”，而是重新校准：

- 哪些地方已经对齐到 `claude-code-best` 主线
- 哪些差距属于命令 / 界面层
- 哪些差距属于接口 / 控制面
- 哪些差距是更深的 runtime 实现缺口

本轮审计只看三层：

1. 命令面
2. 接口面
3. 深层实现面

## 审计基线

### `claude-code-best` 参考落点

- `README.md`
- `package.json`
- `src/commands.ts`
- `src/types/command.ts`
- `src/query.ts`
- `src/query/stopHooks.ts`
- `src/services/tools/toolOrchestration.ts`
- `src/main.tsx`
- `src/remote/RemoteSessionManager.ts`

### `xagents` 当前落点

- `README.md`
- `notes/claude-code-best-mainline-plan.md`
- `notes/claude-code-best-breakdown.md`
- `crates/cli/src/main.rs`
- `crates/runtime/src/lib.rs`
- `crates/session/src/lib.rs`

## 先给结论

`xagents` 当前并没有偏离 `claude-code-best` 主线到不可收拾的程度。  
相反，在“session / resume / pending approval / in-process live control / compaction 行为化”这条 runtime 主链上，`xagents` 已经补出了不少 `claude-code-best` 没有显式强类型化的面。

真正还大的差距，不在最近这些 reconnect 小 patch 本身，而在下面三块：

1. `claude-code-best` 有一整层“命令系统即运行时入口”的架构，`xagents` 目前还只有 process-level CLI subcommands。
2. `claude-code-best` 已经有远端 / bridge / control request 生命周期，`xagents` 目前仍停在 same-process runtime control surface。
3. `claude-code-best` 的 query loop 还带着 stop hooks、自动后台工作、并发工具编排、交互式 app state；`xagents` 目前只对齐了更窄的 runtime 主链，没有对齐这层 richer orchestration。

## 已对齐或部分对齐的地方

### 1. Session / Resume 已经是一等 runtime 能力

`claude-code-best` 把 session、resume、remote session 当作头等实体。  
`xagents` 这一块已经明显不是空白：

- `crates/runtime/src/lib.rs`
- `crates/session/src/lib.rs`
- `README.md`

当前已经有：

- `start_task*` / `continue_session` / `resume_session`
- pending approval inspection / resolution
- unified session control boundary inspection
- same-process live attach / reconnect / ownership claim / claim-aware interrupt
- compaction checkpoint 与 resumed context 重建

结论：

- 这块不是“完全缺失”
- 但它仍然主要停留在 runtime library / CLI 层
- 还没有进入 `claude-code-best` 那种远端控制和交互式 command runtime

### 2. Tool orchestration 已进入主链，但仍偏窄

`claude-code-best` 的工具执行不是边角料，而是 query loop 正中间的一层。  
`xagents` 现在也已经不是“工具函数直调”：

- `crates/runtime/src/lib.rs`
- `crates/tools/src/lib.rs`
- `crates/session/src/lib.rs`

当前已经有：

- tool requested / approval / started / stdout chunk / completed / failed / cancelled 边界
- pending approval suspend/resume
- timeout / recovery class
- same-process live cancel

结论：

- 这块已经进入主链
- 但还没有对齐 `claude-code-best` 那种“并发安全工具批处理 + 命令系统 + richer stop lifecycle”

### 3. Compaction 已经进入行为链，而不只是 persistence

这一点 `xagents` 其实已经做得比很多“移植早期”仓库更扎实：

- `notes/claude-code-best-mainline-plan.md`
- `crates/runtime/src/lib.rs`
- `crates/session/src/lib.rs`

当前 compaction 已经影响：

- active history window
- resumed context
- planner prompt rebuild
- queue restoration

结论：

- 这块已经属于“部分对齐且方向正确”
- 不是当前最大的 gap

## P0 Gap：深层运行时主线仍缺的能力

### P0-1: 缺少“命令系统即运行时入口”的统一架构

**参考仓落点**

- `/Users/dev/workspace2/agents_research/claude-code-best/src/commands.ts`
- `/Users/dev/workspace2/agents_research/claude-code-best/src/types/command.ts`
- `/Users/dev/workspace2/agents_research/claude-code-best/src/main.tsx`

**当前仓落点**

- `/Users/dev/workspace2/agents_research/xagents/crates/cli/src/main.rs`

**差距说明**

`claude-code-best` 的命令不是薄 CLI 开关，而是 query / REPL / local JSX / prompt command / forked command 的统一系统。  
它的 command type 明确区分：

- `PromptCommand`
- `LocalCommand`
- `LocalJSXCommand`
- `immediate`
- `context: inline | fork`
- `availability`
- `disableNonInteractive`

`xagents` 当前只有 process-level clap subcommands：

- `run`
- `continue`
- `resume`
- `cancel`
- `approve`
- `deny`
- `trace`
- `trace-search`
- `schema`

**判断**

- 这是深层架构差距，不是“命令数量少”这么简单
- `xagents` 目前没有“命令即 runtime node”的中间层
- 这会直接限制后续把 planner / control / workflow / review / buddy 类能力做成 first-class runtime command

**建议优先级**

- 高
- 但不建议直接抄 slash command 表层
- 应先定义 `xagents` 自己的 command abstraction，再决定 CLI/TUI 如何消费

### P0-2: 缺少真正的 remote / bridge control plane

**参考仓落点**

- `/Users/dev/workspace2/agents_research/claude-code-best/src/remote/RemoteSessionManager.ts`
- `/Users/dev/workspace2/agents_research/claude-code-best/src/remote/SessionsWebSocket.ts`
- `/Users/dev/workspace2/agents_research/claude-code-best/src/bridge/remoteBridgeCore.ts`

**当前仓落点**

- `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/crates/cli/src/main.rs`

**差距说明**

`claude-code-best` 已经有：

- `control_request`
- `control_response`
- `control_cancel_request`
- remote permission request lifecycle
- reconnecting websocket
- viewer-only session mode
- remote interrupt / permission response

`xagents` 当前虽然已经有：

- pending approval request id
- same-process live attach / reconnect
- claim-aware inspection / interrupt

但这些都还停在：

- in-process runtime API
- 本地 CLI 按 `session_id` 调用

还没有：

- 远端 session manager
- transport 层 control message protocol
- reconnecting remote session lifecycle
- viewer / controller 分离语义

**判断**

- 这是当前最核心的接口面差距
- 也是 `xagents` 继续对齐 `claude-code-best` 时最容易从“runtime-only 小 patch”过渡到真正 control plane 的位置

**建议优先级**

- 高
- 下一阶段可以先做 design / contract audit
- 不建议直接跳去 CLI 命令兼容，应该先做 runtime/transport contract

### P0-3: 缺少 query loop 的 richer orchestration 层

**参考仓落点**

- `/Users/dev/workspace2/agents_research/claude-code-best/src/query.ts`
- `/Users/dev/workspace2/agents_research/claude-code-best/src/query/stopHooks.ts`
- `/Users/dev/workspace2/agents_research/claude-code-best/src/services/tools/toolOrchestration.ts`

**当前仓落点**

- `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`

**差距说明**

`claude-code-best` 的 query loop 不只是“请求模型 -> 跑工具 -> 存 session”。  
它额外带着：

- token budget tracking
- max-output / compact / recovery loop
- stop hooks
- prompt suggestion / auto dream / background bookkeeping
- command queue manager
- tool batch concurrency partition

`xagents` 当前 runtime 主链已经比较清楚，但 richer orchestration 还没有：

- 没有 stop hook lifecycle
- 没有 post-turn automation spine
- 没有 command queue manager
- 没有并发安全工具批处理层

**判断**

- 这是最典型的“深层行为差距”
- 不是 CLI 表层问题
- 也不是继续扩 session control 就能自然补上的

**建议优先级**

- 高
- 但应该拆小：先补 stop lifecycle，还是先补 concurrency-safe tool orchestration，需要再定主题

## P1 Gap：接口与产品层的中等差距

### P1-1: 缺少动态 skills / plugins / command loader

**参考仓落点**

- `/Users/dev/workspace2/agents_research/claude-code-best/src/commands.ts`
- `/Users/dev/workspace2/agents_research/claude-code-best/src/skills/loadSkillsDir.ts`
- `/Users/dev/workspace2/agents_research/claude-code-best/src/utils/plugins/loadPluginCommands.ts`

**当前仓落点**

- `/Users/dev/workspace2/agents_research/xagents/profiles/`
- `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`

**差距说明**

`xagents` 现在有 profile、provider trait、capability registry，但没有：

- command/skill/plugin 的动态装配入口
- runtime command registry
- plugin-provided command surface

这意味着 `xagents` 目前更像“有 runtime 核心，但还没有 command ecosystem”。

### P1-2: 缺少交互式入口与 app-state 驱动层

**参考仓落点**

- `/Users/dev/workspace2/agents_research/claude-code-best/src/main.tsx`

**当前仓落点**

- `/Users/dev/workspace2/agents_research/xagents/crates/cli/src/main.rs`

**差距说明**

`claude-code-best` 的主入口并不是一个薄命令行封装，而是一个带：

- interactive launcher
- resume chooser
- dialog launchers
- state store
- settings/bootstrap/migrations

的 REPL/TUI 入口。

`xagents` 当前 CLI 仍然偏运维 / 调试面，而不是交互式运行时。

### P1-3: 缺少真实 provider / auth / policy integration

**参考仓落点**

- `/Users/dev/workspace2/agents_research/claude-code-best/src/main.tsx`
- `/Users/dev/workspace2/agents_research/claude-code-best/package.json`

**当前仓落点**

- `/Users/dev/workspace2/agents_research/xagents/crates/brains/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/profiles/`

**差距说明**

`xagents` 有 trait 和 binding registry，但还缺：

- 真正的 model/auth provider integration
- policy / managed settings / migrations
- MCP/remote/provider 的成熟装配层

这一条不是“现在做错了”，而是仓库当前仍处于平台底座阶段。

## P2 Gap：表层与生态差距

### P2-1: 命令覆盖面非常窄

`claude-code-best` 的 `src/commands.ts` 直接装配了大约数十个命令入口，覆盖：

- session
- tasks
- review
- memory
- skills
- plugins
- bridge
- desktop/mobile
- buddy/agents/workflows
- status / usage / stats / env / upgrade

`xagents` 现在只有 9 个 process subcommands。  
这是事实差距，但它本身不是当前最深的主线问题；更深的问题是前面的“命令架构缺失”。

### P2-2: 运营与工程外围能力尚未对齐

`claude-code-best` 还有：

- analytics
- growthbook
- sentry
- feature flags
- docs site
- install/update health-check

`xagents` 当前重点仍在 runtime 主链，不适合把这些外围能力当成最近阶段主线。

## 建议的下一阶段主题

如果按照“先对齐 `claude-code-best`”的目标继续推进，而不是继续追 runtime 小 patch，我建议下一阶段按下面顺序选题：

1. **Command Abstraction Audit / Design**
   - 目标不是做更多 CLI 子命令
   - 而是定义 `xagents` 自己的 first-class command model

2. **Remote / Bridge Control Plane Audit**
   - 从 current same-process control surface 走向真正 transport-aware control plane
   - 先定 contract，不先做 CLI

3. **Stop Lifecycle / Post-Turn Orchestration**
   - 对齐 `query.ts + stopHooks.ts` 这一层 richer runtime behavior

4. **Tool Orchestration Concurrency Layer**
   - 审计 `runTools` 并发安全批处理和 `xagents` 当前串行执行之间的差距

5. **Interactive Runtime Entry Surface**
   - 最后再看 TUI / REPL / session chooser / app state

## 不建议的误区

当前最不该做的三件事：

1. 继续顺着最近的 reconnect/runtime 小 phase 惯性往前补细枝末节。
2. 直接追 `claude-code-best` 的 slash command 数量。
3. 在没有 command abstraction 和 control plane contract 的情况下，先做 CLI attach/reconnect 或 bridge 表层。

## 最终判断

`xagents` 当前并不是“主线偏了”，而是已经把一条相对窄但扎实的 runtime 主链走深了。  
现在真正需要重排优先级的地方是：

- 从“runtime 局部边界继续打磨”
- 转向“命令架构 / control plane / richer orchestration”三条更大的参考差距

如果后续要继续写计划，不应该再从最新 commit 倒推下一 phase，而应该从这份 gap list 的前 3 项重新开题。
