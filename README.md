# xagents

[![CI](https://github.com/ifquant/xagents/actions/workflows/ci.yml/badge.svg)](https://github.com/ifquant/xagents/actions/workflows/ci.yml)

`xagents` 是一个用 Rust 构建的 multi-agent runtime。它的目标不是只复刻一个 coding CLI，而是先做出稳定的 agent orchestration、tool execution、session persistence 和 profile 装配底座，再在这个底座上扩展 coding agent 与各类领域 agents。

当前仓库的参考优先级是：

- 第一参考：`claude-code-best`
- 第二参考：`claw/openclaw`
- 低优先级噪声对照：`claw-code`

## 当前状态

当前已落地的实现包括：

- Rust workspace + 7 个 crates
- 可运行的 `xagents-cli`
- `profiles/` 中的可加载 agent profiles
- `Coordinator -> Worker -> Tool -> Merge -> Session Persist` 基础闭环
- turn 级事件和多轮 turn loop 边界
- coordinator-driven turn planning
- compaction hook 与 compaction artifact 落盘
- active history window 恢复边界
- resumed context 重建接口
- session continue 执行入口
- resumed natural-language planning hint
- planner prompt rebuild hook
- resumed coordinator routing heuristic
- planner router extension point
- profile-based planner router selection
- planner router binding registry
- profile capability registry
- natural-language worker path backed by model provider binding
- explicit knowledge/action worker paths backed by brain bindings
- heuristic planner routing for knowledge/action natural-language requests
- async profile-aware/model-backed planner routing
- structured `PlanDecision` planner contract
- queue-aware `PlanningArtifact` / `TaskQueue` planner contract
- planner decision events in the execution log
- planning trace ids across planner and execution events
- session-level planning trace replay API and CLI view
- planning trace summaries for fast listing
- `JSONL event log + snapshot + compaction` 持久化
- `shell`、`filesystem`、`search` 三个可执行基础工具，以及预留的 `web` stub
- `ModelProvider` / `KnowledgeProvider` / `ActionProvider` 三类 provider trait、`BrainRegistry` binding registry，以及 planner / critic model binding 装配
- execution event / planner context packet / tool call / tool result / snapshot / compaction / remote control / remote manager bridge contract schema bundle 导出

当前还没有做的部分：

- 独立 child session 生命周期和更完整的多 agent 调度策略
- 真实模型驱动的 summarize / context compaction 策略
- 真实 model / knowledge / action brain adapters
- daemon / RPC
- 完整 TUI / Claude Code 风格命令兼容

runtime 库侧现在还额外公开了一个 in-process live session API：调用方可以启动 live run 后立刻拿到带显式 `session_id` 和 live generation ownership 的 `LiveSessionHandle`，同时持有独立的 completion task / future handle，并通过该 live handle 走 generation-aware 的 interrupt / cancel。

在这些 same-process control surface 之上，runtime 现在也有了第一层 built-in command abstraction：`xagents-core` 定义了最小 `RuntimeCommand`/metadata/result contract，`xagents-runtime` 暴露内建 command registry 与 dispatch surface。当前只先落了一条竖切片 `cancel-session`，用来证明“command 可以作为 runtime 节点被执行”，而不是继续停留在 clap 子命令或文档层；还没有扩到 slash commands、plugin loader、remote filtering 或 UI command picker。

在此基础上，runtime 现在还支持一个更小的 same-process attach admission surface：如果调用方已经知道某个 `session_id`，可以在同一进程里显式检查当前 live attach admission，并区分：

- 当前 generation 可附着，返回 `LiveSessionHandle`
- 当前没有 live entry
- 当前 live entry 已 cancelled
- 当前 live entry 正在 terminalizing

保留的便利 API `attach_live_session(...)` 仍然会把这些 admission 状态折叠成 `Option<LiveSessionHandle>`；而新的 typed attach admission API 只是把 runtime 内部已有状态显式暴露出来，帮助调用方看见“为什么这次 attach 失败”。

与 live attach admission 并行，runtime 现在也支持对 persisted waiting-for-approval boundary 做 typed inspection：调用方可以按 `session_id` 查询当前是：

- 仍在等待审批，并拿到当前 `PendingToolApprovalHandle`
- 当前不在 waiting-for-approval 边界
- 当前 session 已 cancelled，因此也不存在活跃的 pending approval boundary

这个 handle 仍然只使用当前已有的 runtime identity：

- `session_id`
- `task_id`
- 当前 pending approval payload（其中现在会显式带出独立 `request_id`）

它的作用是把“inspect 到的审批边界”做成 first-class runtime handle，方便调用方直接继续 approve / deny，而不用再从多处 API 手工拼 `session_id`、`task_id` 和当前 pending payload。这个 payload 现在会在 runtime 进入 `WaitingForApproval` 时 mint 一个独立 `request_id`，并在 snapshot / resume / inspection handle 里持续保留。

在此基础上，runtime 现在还支持对这个 `PendingToolApprovalHandle` 做 typed resolution inspection：调用方可以显式检查这个 handle 当前是否仍然可解析，还是已经变成：

- session 已 cancelled
- 当前已经不再 waiting
- call id 已 stale / 不再指向当前 waiting boundary

这一步仍然只是在 runtime 内部把“这个 handle 现在还能不能 resolve”说清楚。现在的 admission 规则是：如果当前 waiting boundary 和被检查的 handle 都有 `request_id`，就优先按 `request_id` 匹配；只有 legacy snapshot / event-only 这类 `request_id = None` 的兼容路径，才回退到 `session_id + call.id`。

这里要注意语义差别：waiting-for-approval 仍然不是 retained live ownership。runtime 进入 `WaitingForApproval` 时，live ownership 还是会像之前一样被注销；新的 typed inspection、handle 和 resolution inspection 只是把持久化下来的审批边界显式暴露出来，方便同进程调用方看见并解析当前 control boundary。

在这些分散 inspection 之上，runtime 现在还额外提供一个统一的 typed control-boundary inspection：同一进程里的调用方只给出 `session_id`，就可以一次性看到“当前到底是哪条 control boundary 在拥有这个 session”，并显式区分：

- attached/live 当前 generation
- terminalizing live session
- waiting-for-approval persisted boundary（继续复用 `PendingToolApprovalHandle`，因此 `request_id` 仍然直接可见）
- cancelled
- persisted terminal non-live states：`Completed` / `Failed` / `TimedOut`
- missing / 当前没有 control boundary

这一步仍然只是 runtime library 内部的 same-process visibility 收口，不是新的 attach/reconnect control plane，也不是 CLI attach 或 bridge/remote protocol。

在这层 boundary inspection 之上，Phase 34 现在已经落下第一条更小的 control-request foundation 切片：`xagents-core` 新增了 transport-neutral 的 `ControlRequestRecord` / `ControlRequestId` / `ControlRequestKind` / `ControlRequestState` / `ControlRequestResolutionSummary` / `ControlRequestTarget` 最小 contract，`xagents-session` 和 `xagents-runtime` 则先把两类当前最稳定的边界投影进去：

- active pending approval 会被映射成 `ToolApproval` 类型的 open control request
- cancelled session 会被映射成 `SessionCancel` 类型的 resolved control request summary

这里故意只先覆盖这两类已经有真实 runtime/session persistence 支撑的边界。approve / deny / interrupt 的统一 resolver contract、reconnect ownership rejection、以及任何 websocket / bridge / remote transport 仍然留在 Phase 34 后续切片。

在第二条更小的 Phase 34 切片里，这层 projection 又继续向前推进了一步：resolved pending approval 现在也会被映射回统一 `ControlRequestRecord`，而不是在 approve / deny 之后又退回到零散事件语义。当前已覆盖的 resolved `ToolApproval` summary 包括：

- `Approved`
- `Denied { reason }`
- pending approval 与 `SessionCancelled` 重叠时的 `Cancelled { reason }`

在最新这条更小的 Phase 34 切片里，runtime 还把 pending approval 的 raw approve / deny resolution path 内部收口成同一条 workflow：`session_id + call_id` 和 `session_id + request_id` 两组 public API 仍然保持不变，但它们现在都会先走同一段 pending boundary extraction、request-id / call-id matching 和 control-request resolution bookkeeping，再按 approved / denied 两个分支继续执行。

这一步仍然只是在 runtime 内部收口 approve / deny，不等于已经把 raw `approve/deny/cancel/interrupt` API 全部改造成统一 resolver。

在这条共享 workflow 之上，runtime 现在又补了一层更高的 control-request inspection matrix，专门给 same-process 调用方减少 fan-out 胶水。`inspect_control_request_matrix(session_id)` 会一次性返回两部分 typed 信息：

- 当前 `ControlRequestRecord` 投影；可能是 active pending approval，也可能是 resolved approval / cancel summary
- 当前 boundary / rejection matrix：`WaitingForApproval`、`OwnershipConflict`、`Terminalizing`、`Cancelled`、persisted `Completed` / `Failed` / `TimedOut`、`Missing`，以及仍然 attachable 的 live generation

如果调用方手里已经拿着旧的 `PendingToolApprovalHandle`，还可以再用 `inspect_pending_tool_approval_handle_matrix(...)` 直接看见它当前属于：

- `Current`
- `MissingSnapshot`
- `StaleHandle`
- `NotWaiting`
- `Cancelled`

这两层 matrix 只是把现有 inspection 结果按 control-request 视角重新投影出来，不会替换旧的 `inspect_control_request(...)`、`inspect_pending_tool_approval_handle(...)`、`inspect_claim_aware_reconnect_admission(...)`，也不会改 CLI、bridge 或 raw mutator 语义。

这层 matrix 现在还额外保证“单次返回值内部自洽”：每次 matrix 都会先抓取一次共享底层 observation，再从这同一份 observation 投影出 request 和 boundary / handle state，而不是分多次 `await` 去拼装可能彼此跨时态的结果。也就是说，调用方看到的不会再是 `Some(Open)` request 配上已经变成 `Cancelled` / `Completed` 的 boundary，或者 `NotWaiting` 却还带着旧的 open request 这类自相矛盾组合。

在统一 inspection 之上，runtime 现在还额外提供了一个更聚焦的 typed attach/reconnect admission inspection：它直接把当前 `SessionControlBoundaryInspection` 投影成“同一进程里的新调用方现在能不能按这个 `session_id` attach/reconnect”。这个只读结果会显式区分：

- 当前 live generation 可 attach，返回 `LiveSessionHandle`
- 当前被 waiting-for-approval boundary 阻塞，继续复用 `PendingToolApprovalHandle`，因此 `request_id` 仍然直接可见
- 当前 live generation 正在 terminalizing，因此暂时不可 attach/reconnect
- 当前 session 已 cancelled
- 当前 session 已进入 persisted `Completed` / `Failed` / `TimedOut`
- 当前没有任何 session boundary

这一步仍然只是 runtime library 内部的 same-process admission groundwork。它不改变 `attach_live_session(...)`、`interrupt_live_session(...)`、pending approval resolution 或 unified control-boundary inspection 的原有语义；也仍然不是 CLI reconnect、bridge protocol 或跨进程 live ownership 恢复。

在这层 typed admission inspection 之上，runtime 现在还额外提供了一个同样严格限定在 same-process 的 atomic attempt API：调用方可以直接对 `session_id` 调用 `attach_reconnect_session(...)`，一次性拿到三类结果之一：

- 当前 generation 已 attach 成功，并 mint 一个 runtime-only 的 reconnect ownership claim；成功结果会同时返回 live `LiveSessionHandle` 和独立 `ReconnectOwnershipClaim`
- 当前 live generation 已经被同进程里的另一个 reconnect claimant 占有，此时不会再返回第二个 success，而是显式返回 typed `OwnershipConflict`
- 当前不能 attach/reconnect，但会继续保留和 admission inspection 一致的 typed blocked reason：waiting-for-approval、terminalizing、cancelled、`Completed` / `Failed` / `TimedOut`、missing

这个 API 的意义不再只是把“先 inspect，再根据 attachable 分支单独 attach”收口成一次 runtime 调用，还把 same-process reconnect ownership 做成 first-class runtime 语义。这里要刻意区分：

- live execution handle 仍然是 `LiveSessionHandle`
- reconnect ownership 现在是单独的 runtime-only claimant lease，不会复用 live handle 本身
- runtime 额外提供了 release API，用来显式释放这个 reconnect claim
- runtime 额外提供了 claim-aware interrupt API：只有仍然持有当前 `ReconnectOwnershipClaim` 的 `AttachedReconnectHandle` 才能中断对应 live generation；成功路径仍然复用已有 generation-aware interrupt/cancel 实现
- ownership 是 generation-scoped：新 live generation 不会被旧 claimant 卡住，旧 claim 的 stale release 也不会清掉新 generation 的 claim

这一步仍然不会改变 `attach_live_session(...)` 这个便利 API 折叠成 `Option<LiveSessionHandle>` 的旧语义，也不会把 attach/reconnect 扩展成 CLI 或 bridge protocol 承诺。

这里要刻意区分边界：

- 这次公开的是 runtime library 内部进程内可用的 live handle
- 现在只做 same-process attach admission visibility，还没有做 attach / reconnect control plane
- waiting-for-approval inspection / handle 依赖 persisted snapshot / resumed context，不代表 session 仍然 live
- pending approval handle 现在已经携带独立 `request_id`，并会在 runtime -> session -> resume 链路里持久化保留
- pending approval handle admission 现在已经优先使用 `request_id`，只有 legacy snapshot / event-only pending approval 才回退到 `call.id`
- pending approval resolution inspection 和薄 resolve helper 现在都遵循同一条 admission 规则：`request_id` 优先，`call.id` 兜底
- raw runtime approve / deny 现在也提供了 `session_id + request_id` 原生入口；如果当前 waiting boundary 没有 `request_id`，新的 request-id API 会显式拒绝，并要求兼容调用方继续走旧的 `session_id + call.id` 路径
- raw runtime approve / deny 的两组 public 入口现在内部共用同一条 pending approval resolution workflow，因此 boundary extraction、legacy fallback 和 control-request-related state transition bookkeeping 不再在 approve / deny 之间各写一份
- 还没有做跨进程 live bridge protocol
- 还没有新增 CLI live control 命令面

也就是说，新的 live control 目前仍然只是库 API：可以在同一进程里检查当前 live attach admission，也可以做一次 attach/reconnect attempt 并拿到 generation-scoped reconnect claim / ownership conflict，还可以检查并拿到带 `request_id` 的 persisted approval boundary handle，或者直接用 `session_id + request_id` 调用新的 raw approve / deny API；但这不是 CLI attach/reconnect，也不是 bridge/remote reconnect 承诺。

## 仓库结构

```text
xagents/
├── .github/workflows/ci.yml
├── Cargo.toml
├── Cargo.lock
├── crates/
│   ├── core/        # IDs、events、states、profiles、tool/result types
│   ├── runtime/     # 调度、状态机、permission gate、执行编排链路
│   ├── tools/       # tool protocol + shell/filesystem/search + reserved web stub
│   ├── session/     # JSONL event log + snapshot + compaction + resume
│   ├── brains/      # ModelProvider / KnowledgeProvider / ActionProvider traits
│   ├── protocol/    # schema 导出
│   └── cli/         # xagents-cli
├── notes/           # 研究拆解、架构文档、Rust 复刻计划
├── profiles/        # 默认 agent profile 配置
├── tutorials/commit/
└── claude-code-tangtao.tar.gz
```

## 快速开始

如果你只是在源码树内试用，直接用 `cargo run -p xagents-cli -- ...` 即可。若要得到一个可放进 `PATH` 的本地 binary，可以运行：

```bash
cargo install --path crates/cli --locked
```

安装后命令名是：

```bash
xagents-cli --help
```

运行测试：

```bash
cargo test
```

提交或开 PR 前建议跑完整 workspace 质量门，这和 CI 保持一致：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo doc --no-deps --all-features
cargo package --workspace --locked
```

查看 CLI 帮助：

```bash
cargo run -p xagents-cli -- --help
```

跑一个默认安全 profile 下的只读工具闭环：

```bash
cargo run -p xagents-cli -- run "search:needle:."
```

用显式 profile 跑任务：

```bash
cargo run -p xagents-cli -- run --profile coding-default "search:needle:."
```

如果需要在首轮执行开始前就固定 session identity，可以显式传入 `--session-id`：

```bash
cargo run -p xagents-cli -- run --session-id my-session --profile coding-default "search:needle:."
```

默认 `run` 仍然会自动分配新的 `session_id`；只有当你需要在首轮执行期间预先持有这个 id，用它驱动外部 `cancel` 或后续控制流时，才需要显式传入。
同一个显式 `session_id` 不能重复 `run`：如果这个 id 已经 live，或者已经有持久化历史，runtime 会直接拒绝，避免把两个首轮执行混进同一个 session。已有 session 的唯一复用入口仍然是 `continue <session-id> ...`。

如果你是在库里直接嵌入 runtime，而不是走 CLI，当前还可以使用新的 start-live API：它会立刻返回 public `LiveSessionHandle` 和独立 completion handle。之后如果你在同一进程里只有 `session_id`，现在有两条 runtime-only 路径：

- 如果你只想看 admission / blocked reason，可以先调用 typed attach admission inspection
- 如果你就是想做一次 same-process atomic attach/reconnect attempt，可以直接调用 `attach_reconnect_session(...)`，拿到 `LiveSessionHandle + ReconnectOwnershipClaim`、typed `OwnershipConflict`，或同样 typed 的 blocked reason

如果 attach/reconnect success 返回了 `AttachedReconnectHandle`，调用方现在还可以直接调用 runtime-only 的 claim-aware interrupt API。这个 mutator 会先确认该 handle 里的 `ReconnectOwnershipClaim` 仍然是当前 live generation 的持有者；如果 claim 已释放、被同 generation 的更新 claim_id 取代，或者已经落到旧 generation，它会显式返回 stale / not-owner 错误，而不会绕过 ownership fence 直接中断。只有 ownership 仍然匹配时，它才会继续复用已有 generation-aware interrupt/cancel 路径。claim 不再需要时，调用方仍可用 runtime-only release API 主动释放。这个 claimant lease 只在当前进程内有意义，也只对对应 live generation 生效。

在这之上，runtime 现在还额外提供了一个 claim-aware 的 attach/reconnect inspection。它和原来的 `inspect_attach_reconnect_admission(...)` 区别只有一处：如果当前 session boundary 仍然是 live attachable，但这一代 live generation 已经被同进程里的另一个 reconnect caller claim 住，新 inspection 会直接返回 typed `OwnershipConflict`，而不是继续报 `Attachable` 然后把冲突推迟到真正的 `attach_reconnect_session(...)`。这个 visibility 仍然只停留在 runtime-only 层，不会暴露内部 `claim_id`，也不会提前承诺 CLI reconnect、bridge protocol 或跨进程 ownership 语义。

保留的 `attach_live_session(...)` 仍然只是一个把非 attachable 情况全部折叠成 `None` 的便利 API。

如果 session 已经进入 `WaitingForApproval`，它仍然会在 live inspection 里表现为 non-live；这时应该改用新的 pending-approval inspection API 去读取 persisted `PendingToolApprovalHandle`，必要时再用 resolution inspection API 检查这个 handle 是否仍然可解析，然后通过 runtime 的薄 resolve helper 或新的 `session_id + request_id` raw API 继续 approve / deny，而不是把它当成 retained live ownership。这个能力仍然只覆盖当前进程内的 runtime control visibility；`request_id` 现在已经是 pending approval handle admission 的首选键，也是新的 raw runtime control surface 的首选键；只有 legacy snapshot / event-only pending approval 才回退到 `call.id`，CLI attach/reconnect、跨进程 bridge protocol 和 remote reconnect 仍然是后续阶段。

如果调用方不想自己 fan out 到 `inspect_live_session(...)`、`inspect_pending_tool_approval(...)` 和 snapshot state，也可以直接使用 unified runtime inspection：它会把 live attach、waiting approval、cancelled、terminalizing 和 persisted terminal states 收口成一个 typed answer。若调用方关心的不是“谁在拥有 control boundary”，而是“我这个新同进程调用方现在能不能 attach/reconnect”，则可以直接调用 attach/reconnect admission inspection，或者一步走 atomic attempt API；前者保留 inspection 语义，后者直接返回 attached handle 或同样 typed 的 blocked reason。三者都依旧只是同进程 runtime 可见性/控制辅助，不会改变 live attach admission、pending approval resolve 规则，也不会让 CLI 自动获得 attach/reconnect 语义。

如果调用方关心的是“当前 control request 本身”和“为什么这个 request 现在不能继续被当前调用方解析/接管”，则应该改用新的 matrix API：`inspect_control_request_matrix(...)` 负责把 request projection 和 ownership / boundary rejection 放进同一个 typed answer，`inspect_pending_tool_approval_handle_matrix(...)` 则负责把已有 handle 投影成 `Current` / `MissingSnapshot` / `StaleHandle` / `NotWaiting` / `Cancelled`。这两条 API 现在都会从单次共享 observation 投影结果，因此更适合作为上层 same-process control UI / adapter 的读取入口；它们仍然只停留在 runtime-only 层，不会新增 CLI protocol。

`resume <session-id>` 是只读回放和上下文重建入口：它不会追加新的事件，也不会再执行下一轮。

```bash
cargo run -p xagents-cli -- resume <session-id>
```

如果当前 session 停在 pending approval，`resume` 现在还会直接打印：

- `pending_approval=true`
- `pending_call_id=...`
- `pending_request_id=...`（如果当前 approval 已经有稳定 request identity）
- `pending_tool_name=...`
- `pending_turn_index=...`
- `pending_trace_id=...`
- `pending_task_step_id=...`

这样就能直接拿 `pending_call_id`，或者在更稳定的 request-id-first 路径上拿 `pending_request_id`，驱动后续控制命令，而不用手动翻状态目录里的 JSONL。

查看某个 session 下的 planning traces：

```bash
cargo run -p xagents-cli -- trace <session-id>
```

查看某条 planning trace 的完整事件链：

```bash
cargo run -p xagents-cli -- trace <session-id> <trace-id>
```

`trace` 有两个互斥模式：不带 `trace-id` 时是 summary query，可以使用 `--path`、`--outcome`、`--sort`、`--group-by` 等筛选 / 聚合参数；带 `trace-id` 时是 detail replay，只打印这条 trace 的完整事件链，不能再混用 query 参数。

注意：显式工具前缀任务（例如 `shell:` 或 `search:`）可能直接走工具执行路径，不一定生成 planning trace。因此 `trace <session-id>` 对这类 session 返回 `total=0` 是正常结果；如果要观察 planner 的 trace，请使用自然语言任务或让 profile 决定 route，再从 trace 列表中复制返回的 `trace_id` 查看详情。

这条 detail 输出现在会优先按 node 展示：

- `observe`
- `plan`
- `execute`
- `merge`

默认 trace 列表现在会先展示 summary 头部信息，例如：

- `trace_request`
- `trace_path`
- `trace_instruction`
- `trace_outcome`
- `trace_events`

`continue <session-id> "继续"` 是真正的执行入口：它会把 `SessionResumed` / `ContextWindowRestored` 追加到事件流，再把新输入送回 runtime loop。

```bash
cargo run -p xagents-cli -- continue <session-id> "继续"
```

`cancel <session-id>` 会对同一个 persisted session 发出取消控制；如果当前 session 正在 live 执行 tool，也会命中 runtime 的 live cancel 路径。CLI 现在仍保持原来的参数形式，但内部已经改为通过 runtime built-in command registry/dispatch 执行这条控制命令，而不是直接从 CLI 调 `cancel_session(...)`：

```bash
cargo run -p xagents-cli -- cancel <session-id> --reason "user interrupt"
```

对于 pending approval session，可以直接继续同一个 session：

```bash
cargo run -p xagents-cli -- approve <session-id> <call-id> --profile coding-default
```

如果 `resume` 已经打印了 `pending_request_id=...`，也可以显式把它传回 CLI，让 adapter 直接走 request-id-first selector：

```bash
cargo run -p xagents-cli -- approve <session-id> <call-id> --request-id <request-id> --profile coding-default
```

或者显式拒绝这次 tool 调用：

```bash
cargo run -p xagents-cli -- deny <session-id> <call-id> --reason "not approved" --profile coding-default
```

同样也支持可选的 `--request-id`：

```bash
cargo run -p xagents-cli -- deny <session-id> <call-id> --request-id <request-id> --reason "not approved" --profile coding-default
```

`approve` / `deny` 仍然要求显式 profile，因为 runtime 会继续复用这份 profile 做 tool allowlist / permission policy 校验，而不是绕过现有执行边界。CLI 本身仍然保持 thin adapter：它只是把 `<session-id> + <call-id> + optional request-id` 包成 runtime command selector，再交给既有 command family / dispatch 路径。

如果只是想读取已经稳定的 Phase 37 transport-neutral manager view，而不是继续发控制命令，可以直接打印某个 session 的 remote control snapshot：

```bash
cargo run -p xagents-cli -- remote-snapshot <session-id>
```

这条命令是只读的。它直接消费 runtime 的 `inspect_remote_control_session_snapshot(...)`，输出 pretty JSON，其中会包含：

- 当前 session 的 remote-control boundary summary
- 当前 session 上的 control request summary（如果有）
- 当前 runtime 进程里已登记的 remote request lifecycle records

它不会创建新的 remote request，也不会暴露 runtime-only handle。需要注意：`requests` 列表来自 manager-side 的进程内 registry。独立 CLI 每次都会新建 runtime，所以它不会跨进程重建以前某次 `remote-forward` 产生的 request registry。

如果已经有某条 remote request 的 `request_id`，也可以只读查看这条 request record：

```bash
cargo run -p xagents-cli -- remote-request <request-id>
```

这条命令同样是只读的。它直接消费 runtime 的 request registry lookup，输出单条 `RemoteControlRequestRecord` 的 pretty JSON，适合做：

- registry 调试
- request lifecycle 复查
- 对某个已知 `request_id` 的精确定位

它不会 forward request，也不会替代 `remote-snapshot` 的 session 级视图。因为 request registry 当前仍然是进程内状态，独立 CLI 调用通常不会复原更早一次进程里登记过的 `request_id`。

如果已经有一份 transport-neutral `RemoteControlRequestEnvelope` JSON，也可以直接让 CLI 做一次 thin forwarding：

```bash
cargo run -p xagents-cli -- remote-forward /path/to/request.json
```

这条命令当前只适合 standalone-safe、持久化边界上可解析的 request kind，例如 pending approval approve/deny 或 persisted session cancel。它不会假装支持那些需要 live runtime ownership 的 remote request kind。

例如一个 session cancel request 可以直接写成：

```json
{
  "request_id": "remote-request-1",
  "session_id": "session-1",
  "actor_role": "Controller",
  "kind": "CancelSession",
  "target": {
    "Session": {
      "session_id": "session-1",
      "generation": null
    }
  },
  "payload": {
    "SessionReason": {
      "reason": "user cancel"
    }
  }
}
```

这条命令仍然是 thin adapter：

- 输入直接是 `RemoteControlRequestEnvelope`
- 输出直接是 `RemoteControlResponseEnvelope`
- CLI 不拆 actor role / target / payload 语义
- CLI 不暴露 runtime-only handle，也不重新包装 transport-neutral contract
- 对 `AttachController` / `AttachViewer` / `ReconnectController` / attached reconnect lease 动作这类依赖进程内 live runtime state 的 request，会直接拒绝而不是假装能从独立 CLI 调通

把 schema bundle 以 pretty JSON 打印到 stdout：

```bash
cargo run -p xagents-cli -- schema
```

当前 bundle 顶层包含：

- `execution_event`
- `planner_context_packet`
- `session_compaction`
- `session_snapshot`
- `tool_call`
- `tool_result`
- `remote_control_request_envelope`
- `remote_control_response_envelope`
- `remote_control_cancel_envelope`
- `remote_control_request_record`
- `remote_control_session_snapshot`
- `remote_manager_bridge_inbound_message`
- `remote_manager_bridge_outbound_message`

这七个 remote-manager / remote-control 顶层 entry 对应已经稳定下来的 transport-neutral contract：

- `RemoteControlRequestEnvelope`
- `RemoteControlResponseEnvelope`
- `RemoteControlCancelEnvelope`
- `RemoteControlRequestRecord`
- `RemoteControlSessionSnapshot`
- `RemoteManagerBridgeInboundMessage`
- `RemoteManagerBridgeOutboundMessage`

CLI / bridge adapter 应直接消费这些 contract，而不是再包一层临时 schema view model。

其中顶层 schema shape 约定为：

以下顶层 schema 暴露 `oneOf` variant schema：

- `execution_event`
- `remote_manager_bridge_inbound_message`
- `remote_manager_bridge_outbound_message`

以下顶层 schema 都保持 `type = object`：

- `planner_context_packet`
- `session_compaction`
- `session_snapshot`
- `tool_call`
- `tool_result`
- `remote_control_request_envelope`
- `remote_control_response_envelope`
- `remote_control_cancel_envelope`
- `remote_control_request_record`
- `remote_control_session_snapshot`

默认状态目录是：

```text
.xagents-state/
├── events/<session-id>.jsonl
├── compactions/<session-id>/<seq>.json
├── snapshots/<session-id>/<seq>.json
└── trace-summaries/<session-id>.json
```

其中 `<seq>` 是 20 位数字文件名，例如 `00000000000000000001.json`。读取 state 目录时，session store 只会把普通文件当作索引 / 状态记录：

- `events/` 只接受合法 session id 对应的 `.jsonl` 文件
- `trace-summaries/` 只接受合法 session id 对应的 `.json` 文件
- `snapshots/` 和 `compactions/` 只接受 `20 位数字 + .json` 的正式状态文件

state store 不会把符号链接当作普通 state 文件或目录处理；如果写入目标已经是 symlink、目录或其他非普通文件，写入会失败，避免 state 目录内的占位文件把读写带到目录外。

state store 还会在读写入口校验 state 根目录本身：缺失的 state dir 在读取时按空状态处理，在写入时自动创建；但如果 state root 已经是 symlink 或普通文件，会直接报错，而不是跟随到别的目录。

snapshot、compaction 和 trace-summary 这类完整 JSON state 文件会先写入同目录临时文件，再通过 rename 替换目标文件；这样正常重写仍可用，但不会用 `fs::write` 直接覆盖目标路径。

events JSONL 仍保持 append-only 语义。Unix 平台上，追加已有 events 文件时会在打开前后比对目标文件的 dev/inode，避免写前校验和实际打开之间的路径替换；缺失 events 文件会用 `create_new` 创建。每次追加事件行后会显式 flush，再继续更新派生的 trace-summary 索引。

如果 `events/`、`trace-summaries/`、`snapshots/<session-id>` 或 `compactions/<session-id>` 这些本应是目录的路径被普通文件占用，读取侧会把它们当成空目录处理，而不是让全局 `trace-search` 或 `resume` 直接失败。

`events/<session-id>.jsonl` 如果缺失或该路径不是普通文件，`resume` 会按空事件流处理；这让目录占位这类不完整本地状态不会阻断一次空恢复。`trace-summaries/<session-id>.json` 是可重建的派生缓存。如果这个文件缺失、是旧格式、JSON 损坏，或者该路径不是普通文件，`resume` / `trace-search` 会回退到 events JSONL 重建 trace summary。相比之下，snapshot、compaction 是恢复语义的一部分；合法状态文件本身损坏时仍会暴露错误。

`profiles/` 默认相对于当前工作目录解析。如果你在仓库外运行 CLI，需要显式传入：

```bash
cargo run -p xagents-cli -- --profiles-dir /absolute/path/to/xagents/profiles run --profile coding-default "search:needle:."
```

CLI 的 `--profile` 只接受简单 profile id，例如 `coding-default`、`domain_blank` 或 `profile.v1`。它不会接受 `../escape`、`nested/profile` 或绝对路径；如果要切换 profile 根目录，应使用 `--profiles-dir`，而不是把路径塞进 profile 名。

## 当前实现边界

### `core`

定义跨 crate 的稳定类型：

- `AgentId`, `TaskId`, `SessionId`, `EventId`
- `AgentRole`
- `ToolCall`, `ToolResult`, `ToolSpec`
- `ExecutionEvent`, `ExecutionState`
- `AgentProfile`, `ExecutionBudget`, `PermissionPolicy`

当前 `AgentProfile` 已经支持从 `profiles/<name>.json` 加载。

### `runtime`

当前运行模型固定为：

- 一个顶层任务对应一个 `Coordinator`
- `Coordinator` 最多派生有限 `Worker`
- `Coordinator` 显式规划下一轮，并通过事件记录 planning 决策
- `Worker` 以 turn loop 形式发起工具调用
- 所有工具执行必须经过 `PermissionGate`
- 所有关键状态变化都落为 `ExecutionEvent`
- turn 级边界通过 `TurnStarted` / `TurnCompleted` 明确落盘
- planning 边界通过 `CoordinatorPlanned` 明确落盘
- 当前已经有一个最小 planning 规则：`search` 成功后，由 coordinator 决定读取第一个命中的文件

### `tools`

当前内置工具：

- `shell`
- `filesystem`
- `search`
- `web` stub：已注册 tool spec，但当前会返回 `NotImplemented`，作为后续网络工具入口预留

随仓发布的 `coding-default` profile 会注册 `shell`，但不会把它放进 `permission_policy.allowlist` 的自动批准集合。`shell` 的 tool spec 也不会把自己声明成 `auto_allowed`；需要执行 shell 的实验 profile 应显式 opt-in，而不是复用默认 profile 的自动权限。

`filesystem` / `search` 只接受工作目录内路径。`search` 在调用 `rg` / `grep` 前会先 canonicalize 校验路径，再转回 workspace-relative path 交给底层命令，并用 `--` 分隔搜索词，避免以 `-` 开头的 pattern 被当作选项解析；底层搜索命令也会在 canonical workspace root 下执行，同时保持后续 follow-up read 能继续消费相对路径。

即使 shell 已被 profile 显式 opt-in，执行前也会先 canonicalize 工作目录，并拒绝非目录 working dir；这样 shell 子进程看到的是稳定的真实 workspace root，而不是未经确认的调用方路径。

### `session`

当前恢复模型：

- append-only JSONL event log
- 周期性 snapshot
- compaction artifact 独立落盘
- `resume(session_id)` 回放和恢复
- `continue_session(session_id, input, profile)` 会在同一 session 上继续追加执行
- `resume` 只负责只读回放和上下文重建，不会追加事件，也不会再次执行一轮；要继续执行必须走 `continue`
- snapshot 会记录 `turns_completed`
- snapshot 会记录 `last_compaction_seq`
- `resume` 会同时返回完整事件流和 compaction 后的 `active_events`
- `resume_context` 会把 `summary + active_events` 组装成恢复后的可消费上下文
- `resume_context` 现在还会返回 typed `SessionMemoryPacket`
- `SessionMemoryPacket` 现在不只带 `open_steps` 文本，还会携带 queue-aware memory：`active_queue`、`active_queue_goal`、`active_queue_done_condition`、`last_queue_update_action`、`active_queue_trace_id`、`active_queue_preplanned`
- `SessionMemoryPacket` 现在也会累计 `status_answer_count`，让恢复策略能区分“第一次问状态”和“已经连续追问过状态”
- `PlannerObservation::ResumedInput` 现在也会显式带 `status_answer_count`，所以 observe-stage trace / replay 不必再反查整个 `memory_packet`，就能知道这次恢复输入已经累计过多少次状态答复
- `SessionMemoryPacket` 现在也会保留 `delegation_history`，让 compaction / resume 不再丢掉哪些 step 触发过委托、委托结果是什么
- 当 resumed session 的 memory 里仍然有 unfinished queue，且新输入是明确的 continuation 请求（如 `continue` / `resume` / `继续`），runtime 现在会直接恢复这条 queue，而不是先把它重新交给 planner 改写一遍
- 如果这条 unfinished queue 来自 `preplanned` control-path continuation，而且 planner budget 已经很低，像 `finish it` / `wrap up` / `收尾` 这类低信息量收尾请求也会直接续跑 active queue，避免恢复时再白白消耗一轮 planner
- 恢复后的 `status-check` 类请求（如 `what next`、`what should we do next`、`当前状态`）现在会优先直接用 resumed planner prompt 里的 `SessionMemoryPacket` 和 queue 线索生成状态答复，不再默认调用 model provider；它仍然不会误触发 queue 续跑或再消耗一轮 planner routing
- 当 session memory 已经记录过 status answer 时，恢复后的模糊追问（如 `then what`、`然后呢`、`下一步呢`）也会直接走这条 memory-based status path，而不是重新触发 planner/model
- 如果 session memory 已经记录过 status answer，而且 planner budget 已经很低，恢复后的低信息量确认词（如 `go ahead`、`continue then`、`那就继续`）现在也会直接续跑 unfinished queue，而不是再为这种“看完状态后确认继续”的请求白白走一轮 planner
- 这类 resumed status-check，以及 direct resume unfinished queue 这类“不消耗 planner round 的恢复回合”，现在也会显式写进 coordinator 事件协议：`CoordinatorObservationRecorded`、`PlannerDecisionRecorded`、`CoordinatorPlanned` 都会带 `non_consuming_resumed`
- 如果这条 unfinished queue 原本来自 `preplanned` control-path continuation，direct resume 现在会继续把它当成 prepared continuation 落盘，而不是在恢复时退化回普通 coordinator planning
- direct resume 产生的 `TaskQueueRecorded` 现在会显式使用 `QueueUpdateAction::Resume`，不再把“继续旧 queue”伪装成一次新的 `Replace`
- 对于 `QueueUpdateAction::Resume`，事件和 memory 现在还会显式带 `ResumeProvenance`，区分这是显式 `continue/resume`、low-budget preplanned wrap-up，还是“status-check 之后的确认继续”
- `SessionMemoryPacket` 现在还会累计 `resume_provenance_history`，而且 `PlannerObservation::ResumedInput` / `PlannerContextPacket` 也会显式带上这组历史计数，不必再从事件流倒推“恢复 heuristic 之前命中过几次”
- `SessionMemoryPacket` 现在还会进一步累计 `resume_confirmation_source_history`，并为当前 active queue 单独保存 `active_queue_resume_confirmation_source`；`PlannerObservation::ResumedInput` / `PlannerContextPacket` 也会直接带上这组 source history，所以 runtime 和 planner 不必继续靠 provenance 名字字符串去判断“这是一条 LowBudget 确认链，还是一条 HistoryBased 确认链”
- `SessionMemoryPacket` 现在也会累计 `plan_control_kind_history`；`PlannerObservation::ResumedInput` / `PlannerContextPacket` 同步带上这组 typed control history，这样恢复态 planner 不只知道“之前确认链来自哪种 provenance/source”，还知道“这个 session 之前实际命中过哪些 typed control path”
- runtime 现在也直接消费这组 `plan_control_kind_history`：如果 `resume_confirmation_source_history` 还不够完整，direct resume 的恢复确认判定也会回退到 `ResumedHistoryConfirmationFollowUp` / `ResumedLowBudgetConfirmationFollowUp` 这些 typed control path，而不是只剩 planner 侧能看懂这条历史
- session memory 回放现在也会直接从 `PlannerDecisionRecorded.decision.control` 重建 `resume_confirmation_source_history`，并在 `QueueUpdateAction::Resume` 缺少 provenance source 时回退到最近的 typed planner control source；也就是说，恢复包里的 confirmation source 不再只依赖 provenance 事件链，typed control metadata 本身也会被折算成 source history
- 在这组 source / control history 之上，`SessionMemoryPacket`、`PlannerObservation::ResumedInput` 和 `PlannerContextPacket` 现在还会显式带 `dominant_resume_confirmation_pattern`，把“当前更该按哪种 resumed confirmation 语义解释弱确认词”收口成一个 typed 顶层 hint，而不是继续让 runtime / planner 自己扫描历史数组猜
- runtime 和 built-in planner 现在都会优先消费这条 dominant pattern：如果恢复态历史是混合的，`HistoryBased` 与 `LowBudget` 不再用“出现过就算命中”这种粗糙规则互相覆盖，而是按 dominant pattern 决定 direct resume、frontload 的 queue action，以及 `Stop` / `Replace` 这种后续收尾语义
- 更进一步，frontloaded resumed confirmation 现在也不再只按 dominant pattern 的 `source` 决策；如果 dominant pattern 已经明确到 `ResumedResumeConfirmationFollowUp` 这种 low-budget 侧的具体 `control_kind`，planner/runtime 会把这个 typed control kind 保留下来，而不是前置时又统一压回 `ResumedLowBudgetConfirmationFollowUp`
- 与此同时，这两个 low-budget 侧的 typed control kind 也不再共用完全相同的 frontloaded follow-up goal：`ResumedResumeConfirmationFollowUp` 会显式强调“保留 continuation context 后再收尾”，而基础的 `ResumedLowBudgetConfirmationFollowUp` 仍保持更通用的 low-budget 收尾语义
- 这条分化现在也进入了 queue action：基础的 `ResumedLowBudgetConfirmationFollowUp` 仍然走 `Replace` 型 frontload，而强调 continuation context 的 `ResumedResumeConfirmationFollowUp` 会改走 `Append`，把确认式收尾接回现有上下文，而不是覆盖掉它
- 为了让这类 `Append` 型 resumed confirmation 不再和普通 append merge 混在一起，`TaskQueueRecorded` 现在也会显式带上 resumed-confirmation 的 typed metadata，session trace 则会把它显示成单独的 `resume-append-plan`
- `PlanningTraceSummary`、trace query 和 aggregate 现在也会把这条 dominant pattern 当成正式分析维度：可以直接按 dominant source / dominant control kind 过滤，也可以用 `dominant-resume-confirmation-pattern` 做 group-by，而不必再把 source history 和 control history 手工 join 一遍
- 在此基础上，`trace-search` 现在还支持 `path + dominant_resume_confirmation_pattern` 和 `outcome + dominant_resume_confirmation_pattern` 复合分组，所以 dominant pattern 不再只是“最终解释结果”的单维统计，也能直接和执行路径、收尾结果一起做跨 session 聚合
- 这条分析轴现在也补成了三维：`path + outcome + dominant_resume_confirmation_pattern` 可以直接聚合“哪类 dominant resumed-confirmation pattern，最终沿哪条执行路径，落成什么收尾结果”，不需要再手工拼两次 grouped query
- 对于 low-budget frontloaded 的 resumed confirmation，planner 现在也会把 `confirmation_source` 和 `status_answer_count` 显式写进 `PlanControlMetadata`，不再让这类前置型 control artifact 比非前置型 resumed confirmation 丢掉更多上下文
- session trace summary 现在也会直接消费这组 control metadata：即使一条 frontloaded resumed confirmation trace 还没有额外的 `StatusAnswerRecorded` 或 resume provenance 事件，`PlanningTraceSummary` 也能从 `PlannerDecisionRecorded.decision.control` 里直接恢复 `resume_confirmation_source` 和 `status_answer_count`
- `trace-search` 现在还支持把 `resume_confirmation_source` 和 `plan_control_kind` 直接组合分组，所以像 `HistoryBased + ResumedHistoryConfirmationFollowUp` 与 `LowBudget + ResumedLowBudgetConfirmationFollowUp` 这样的 frontloaded confirmation 模式已经可以直接聚合出来
- 在此基础上，`trace-search` 现在还支持 `path + resume_confirmation_source + plan_control_kind` 三维组合，所以像 `path:model + HistoryBased + ResumedHistoryConfirmationFollowUp` 这类 frontloaded confirmation pattern 也能直接做跨 session 聚合
- `trace-search` 现在也支持 `outcome + resume_confirmation_source + plan_control_kind` 三维组合，所以像 `outcome:message_merged + HistoryBased + ResumedHistoryConfirmationFollowUp` 这样的确认收尾结果模式也能直接聚合出来
- 对 `Append` 型恢复续跑，`trace-search` 现在也支持把 `resume_confirmation_source` 和 `resumed_append_state` 直接组合分组，所以像 `HistoryBased + none`、`LowBudget + single`、`LowBudget + multiple` 这样的 resumed append pattern 已经可以直接聚合出来
- 在此基础上，`trace-search` 现在还支持 `path + resume_confirmation_source + resumed_append_state` 和 `outcome + resume_confirmation_source + resumed_append_state`，因此 `Append` 型恢复确认已经能直接按执行路径和收尾结果做复合统计，而不是只看独立维度
- 这组 `resumed append` 信号现在也开始回流到 control-plane：`SessionMemoryPacket`、`PlannerObservation::ResumedInput` 和 `PlannerContextPacket` 都会显式携带 `resumed_append_state`，所以 planner/runtime 不必再从 trace query 结果反推“这条恢复确认链是否已经 append 过很多次”
- 在此基础上，如果 dominant low-budget confirmation 已经进入 `ResumedResumeConfirmationFollowUp`，并且恢复链里已经出现 `multiple` append，planner 现在会把后续弱确认的 frontloaded follow-up 从继续 `Append` 收紧成 `Stop` 型收尾，避免 continuation-preserving confirm 一直把 active queue 越接越长
- runtime 的 direct-resume 启发式现在也与这条策略对齐：对于已经进入 `multiple` append 的恢复确认链，`ok` / `好的` / `行` 这类弱确认词不会再直接 `Resume` 跳过 planner；如果这条链已经是 repeated continuation-preserving stop，`go ahead` 这类更强的 continuation confirmation 也会先回到 planner 走 stop-aware follow-up
- 这条 repeated-append 收口现在也不再依赖 low-budget frontload：只要 dominant resumed confirmation 仍然是 `ResumedResumeConfirmationFollowUp`，`multiple` append 本身就足以让 planner 对后续弱确认直接产出 `Stop` 型收尾
- 这条更严格的收口只针对 repeated continuation-preserving stop 链；history-based stop 链仍然保留原来的强确认直连余地，所以这两类恢复确认现在已经是分层收口，而不是同一套 continuation 规则
- 这条分层现在也进入了显式 `wrap up` / `收尾` 请求：如果 resumed chain 已经带有 dominant stop reason，runtime 不会再把它当成普通 low-budget preplanned wrap-up 直接续跑，而是交回 planner 产出 stop-aware finish artifact
- 对 repeated continuation-preserving stop，这条 finish 路由现在也直接信任 `dominant_resume_stop_reason`，不再额外依赖 `resumed_append_state == Multiple` 才收口；所以像 `go ahead` 这类强 continuation confirmation，以及显式 `finish it` / `wrap up`，只要已经落在 repeated-stop dominant 链上，就会先回 planner，而不是 silent resume
- planner 对这类 finish artifact 也已经显式分化：history-based stop 会走 `finish the resumed confirmation flow and stop cleanly after history-based confirmation`，而 repeated continuation-preserving stop 会走 `finish the resumed confirmation flow and stop without extending the queue after repeated continuation-preserving confirms`
- 这层分化现在不只停在 follow-up goal 文案：frontloaded artifact 的 `done_condition` 和 `replan_reason` 也已经拆开，所以 replay / memory reconstruction 可以直接看出这是“history-based clean stop”，还是“repeated continuation-preserving stop without extending the queue”
- session trace 现在也直接把这层 outcome 语义收进可见输出：`TaskQueueRecorded` 的 trace node 会显式带 `stop_outcome=history-based-clean-stop` 或 `stop_outcome=repeated-continuation-preserving-stop`，而 `PlanningTraceSummary.outcome` 也会在这类 stop queue 上落成同名 typed label，不必再只靠 `done_condition` 长文案手工判断
- 在此基础上，aggregate / comparison / CLI 现在也会把这两类 typed stop outcome 当成单独统计口径输出：`stats_stop_aware_outcome_*`、`baseline_stats_stop_aware_outcome_*`、`delta_stop_aware_outcome_*` 可以直接跨 session 看 clean-stop 与 repeated-stop 的分布和变化，而不必再从通用 `outcome_counts` 里手工筛
- 如果只想把这两类 closure 当成一等维度聚合，`trace-search` 现在也支持 `--group-by stop-aware-outcome`；这条维度只区分 `history-based-clean-stop`、`repeated-continuation-preserving-stop` 和 `unknown`，不继续扩新的组合笛卡尔积
- 为了不让这组 stop-pattern 只停在 query 面，`SessionMemoryPacket`、`PlannerObservation::ResumedInput` 和 `PlannerContextPacket` 现在还会显式带 `dominant_resume_stop_reason`；planner 会把它当成一条顶层恢复提示，在 source/control history 缺口仍然存在时，继续收紧 history-based stop 和 repeated-append stop 的弱确认路由
- runtime 的 direct-resume shortcut 也开始消费这条信号：如果恢复链的 dominant stop reason 已经明确是 `HistoryBasedConfirmation`，`ok` / `好的` / `行` 这类弱确认词不会再绕过 planner 直接续跑，而是交回 planner 走 stop-aware follow-up；强确认词仍然保留 direct resume 能力
- 为了让 replay 不再靠 follow-up goal 文案去猜这类 `Stop` 的来源，`PlanControlMetadata` 和 `TaskQueueRecorded` 现在也会显式带 `resume_stop_reason`；目前至少能区分 `HistoryBasedConfirmation` 和 `RepeatedContinuationPreservingConfirmation`，session trace detail 会直接把它打印出来
- 在此基础上，`trace` / `trace-search` 现在也可以直接按 `resume_stop_reason` 过滤、聚合和分组，所以跨 session 对比 “history-based stop” 和 “repeated-append stop” 时，不必再逐条点开 trace detail 手工判断
- `trace-search` 现在还支持把 `resume_stop_reason` 和 `resumed_append_state` 直接组合分组，因此 “history-based stop + none append” 与 “repeated-append stop + multiple append” 这样的 continuation 收口模式也能直接跨 session 聚合
- 这条 stop-pattern 组合现在还可以继续按执行路径拆开：`path + resume_stop_reason + resumed_append_state` 已经能直接看出是 `knowledge` 路径上的 history-based 收口，还是 `model` 路径上的 repeated-append 收口
- 同时也可以按结果侧拆开：`outcome + resume_stop_reason + resumed_append_state` 现在能直接区分 `message_merged` 型收口和 `status_answered` 型收口分别落在哪类 stop pattern 上
- 除了 path/outcome 视角，`trace-search` 现在也能把 `resume_stop_reason` 和 `dominant_resume_confirmation_pattern` 直接组合起来，因此 stop provenance 已经可以和“这条恢复确认链最终被系统解释成什么主模式”一起看
- 这条 dominant 组合现在也可以按结果侧拆开：`outcome + resume_stop_reason + dominant_resume_confirmation_pattern` 已经能直接看出不同 stop provenance 最后分别落成哪类 dominant confirmation outcome
- 到这里，`path + outcome + resume_stop_reason + dominant_resume_confirmation_pattern` 这条四维诊断轴也已经可用，所以 replay 和 trace-search 可以直接定位“哪条路径上的哪种 dominant confirmation，最终因什么 stop reason 落成什么结果”
- 在此之外，`trace-search` 现在还支持直接聚合 `dominant_resume_confirmation_pattern` 本身，所以 mixed resumed-confirmation history 最终被系统解释成哪条主模式，已经可以跨 session 直接统计
- `dominant_resume_stop_reason` 现在也已经进入 `PlanningTraceSummary`、trace query、aggregate/comparison 和 CLI 输出，所以“当前这条恢复链最主要的 stop interpretation 是什么”不再只能从 event history 手工推断
- `trace` / `trace-search` 现在可以直接按 `dominant_resume_stop_reason` 过滤，并支持 `dominant-resume-stop-reason` group-by；aggregate/comparison 也会直接输出对应的 counts / deltas，因此 dominant stop pattern 已经和 `resume_stop_reason`、`dominant_resume_confirmation_pattern` 一样成为正式分析维度
- 当 session 已经出现过 `LowBudgetStatusFollowUpConfirmation`，恢复后的弱确认词（如 `ok`、`okay`、`好的`、`行`）会在低 planner budget 下沿用这条恢复历史，继续按 direct resume policy 解释，而不是重新把它当成新 planning 请求
- 这条恢复历史现在还可以跨出“最后一轮 budget”本身：只要 session 已经证明过一次 `status-check -> confirmation -> direct resume` 链成立，后续弱确认词也可以在非低预算场景下直接续跑 unfinished queue，并用新的 `HistoryBasedStatusFollowUpConfirmation` provenance 显式落盘
- 一旦恢复确认已经进入 `HistoryBasedStatusFollowUpConfirmation` 阶段，runtime 和 built-in planner 现在都会优先读取显式 `resume_confirmation_source_history`，沿用这条“历史链已成立”的 source，而不再继续把后续弱确认词记成新的 `LowBudgetStatusFollowUpConfirmation`
- 更进一步，planner 现在会把两类 resumed confirmation frontload 成不同的 queue control 语义：`LowBudget` source 会前置成 `Replace` 型收尾 queue，继续保留后续 active-queue 上下文；`HistoryBased` source 会前置成 `Stop` 型收尾 queue，要求这一轮确认式收尾在执行后直接停止，而不是再把旧 queue 带回后续 continuation
- runtime 现在也会真正消费 planner artifact 顶层的 `queue_update_action`，不再把所有 planner 路由结果统一压成 `Replace`；因此 history-based confirmation 的 `Stop` 语义已经从 planner 协议变成了真实执行行为，而不是只留在 trace 描述里。旧事件或旧 provider 如果还把这个动作塞在 `decision.payload` 里，runtime 仍会只在兼容路径上回退解析。
- 在这条协议收口之后，planner/control-path 里剩下的弱类型字符串也继续被提升成了 `PlanControlMetadata`：`kind`、`frontloaded`、`follow_up_goal`、`delegation_result_kind`、`confirmation_source`、`status_answer_count` 现在都有正式字段，不再要求 runtime、tests 或 trace 先去读 `decision.payload` 里的 JSON 约定才能理解一条 plan 的控制语义。
- 这条 direct resume queue 现在还会尽量沿用 memory 里记录的 `active_queue_trace_id`，避免恢复后把同一条未完成工作链切成完全新的 planning trace
- `session` trace node 现在会把 `TaskQueueRecorded { queue_update_action: Resume }` 单独显示成 `resume-plan` / `prepared-resume-plan`，并在 summary 里直接显示 `ResumeProvenance`；trace summary 也会记录 `resume_count`
- `xagents-cli trace` / `xagents-cli trace-search` 现在还可以直接按 `resume_provenance` 过滤，快速找出“显式 continue”、“low-budget preplanned wrap-up”、“status-follow-up confirmation”，以及新的 `HistoryBasedStatusFollowUpConfirmation` 触发的 direct resume traces
- `PlanningTraceSummary` 和跨 session aggregate 现在还会显式记录 `resume_confirmation_source`，把 “LowBudget” 和 “HistoryBased” 这两类恢复确认路径从 provenance 名字里再抽一层，summary/query/replay 不必再自己解释 provenance 才知道这是哪种确认来源
- `trace-search` 的 aggregate/comparison 输出现在也会带 `resume_provenance` 分布和 delta，所以跨 session 看 resumed continuation heuristic 命中情况时，不必再自己扫 summary 列表
- `xagents-cli trace` / `xagents-cli trace-search` 现在也支持按 `resume_confirmation_source` 过滤，aggregate/comparison 输出里也会直接带 `resume_confirmation_source` 分布和 delta
- 对于不带 queue update 的 resumed status-check，trace 现在也会直接显示成 `resume-observe` / `prepared-resume-observe`，而不是继续混在普通 `observe` 里
- `PlannerDecisionRecorded` 现在还会显式区分这次 decision 是否真的消耗了一轮 planner budget；direct resume 和 model follow-up 这类“有 artifact 但没走 planner router”的决策不会再污染后续 control-plane 预算
- `PlanningTraceSummary` 和跨 session aggregate 现在也会记录 `planner_rounds_consumed`，所以 trace 列表和全局搜索都能直接看出哪些 traces 真正花掉了 planner budget
- `xagents-cli trace` / `xagents-cli trace-search` 现在还支持按 `planner_rounds_consumed` 做最小过滤和排序，可以直接筛出“零成本 continuation”与“高 planner 成本”的 traces
- `PlanningTraceSummary` 和跨 session aggregate 现在也会记录 `non_consuming_resumed_count`，所以 resumed status-check / direct resume 这类不花 planner round 的恢复回合，也能直接在 query 层筛和统计
- `PlanningTraceSummary` 和跨 session aggregate 现在也会记录 `status_answer_count`，所以 memory-based resumed status-check 这类直接状态答复，也能直接在 query 层筛和统计
- 对恢复后的非工具前缀输入，worker 默认占位执行会注入 `context_summary` 和 active window 提示
- 恢复后的自然语言输入现在会先重建一个 planner prompt，并通过 `PlannerPromptPrepared` 事件落盘
- coordinator 现在会对部分恢复后的自然语言请求做轻量路由，例如转成 `search:`、`fs:*` 或基于上次输出生成 `shell:`
- resumed routing 现在通过异步 `PlannerRouter` trait 挂接，`coding-default` 默认使用 `model-backed` router

当前默认 compaction hook 已经升级成一个轻量 history window 策略：当 turn 数达到阈值时，生成 `summary + SessionMemoryPacket`，并只保留最近一段 events 作为 active history。

### `brains`

当前已经有接口 + binding registry + 最小 provider factory：

- `ModelProvider`
- `KnowledgeProvider`
- `ActionProvider`
- `BrainRegistry`

当前内置 binding 仍然只是 placeholder，但 runtime 已经会消费三类 binding：

- 非工具前缀输入优先走 `model` binding
- `knowledge:<query>` 走 `knowledge` binding
- `action:<name>:<json>` 走 `action` binding

现在三类 provider 也已经统一到了 typed continuation 边界：

- `ModelProvider::complete(...) -> ModelResponse`
- `KnowledgeProvider::retrieve(...) -> KnowledgeResponse`
- `ActionProvider::invoke(...) -> ActionResponse`

其中：

- `ModelResponse` 可以直接携带 `follow_up_directive`
- `KnowledgeResponse` 和 `ActionResponse` 可以直接携带 `merge_directive`

这意味着 runtime 不再只依赖把 provider 输出 stringify 后再反解析控制语义；`model / knowledge / action` 三条 brain path 现在都具备正式的 provider-to-runtime continuation contract。

`ModelResponse` 也不再只是“普通 completion + 可选 follow-up directive”：

- planner mode 会返回 typed `PlannerArtifact`
- critic mode 会返回 typed `CriticReview`
- 普通 worker model path 仍然走普通 `Completion`

因此 planner router 和 critic review 现在优先消费显式 mode-specific payload，而不是继续把 model provider 当成“返回一段字符串，再由 runtime 猜它是不是 planner/critic 输出”。

这两种 mode 也已经从 `complete(...)` 分离成了显式 provider capability：

- `ModelProvider::plan(...) -> Option<PlanningArtifact>`
- `ModelProvider::critique(...) -> Option<String>`

runtime 现在会优先走这两个专用入口；只有 provider 还没实现这些能力时，才会回退到旧的 `complete(...)` 路径。因此 `worker completion`、`planner routing`、`critic review` 现在已经开始共享同一个 binding，但不再共享同一个调用面。

这组 capability 也已经进入 profile 装配层：

- `planner_brain_binding`
- `critic_brain_binding`

这两个字段允许 profile 显式声明：

- planner 应该用哪个 model-capable binding
- critic 应该用哪个 model-capable binding

如果不显式设置，它们会回退到普通 `brain_bindings` 里解析出来的 worker model；如果显式设置了非 model binding，profile 校验会直接失败。

这组控制面装配也已经进入独立 policy 层：

- `control_plane_policy.planner_timeout_secs`
- `control_plane_policy.critic_timeout_secs`
- `control_plane_policy.max_planner_rounds`
- `control_plane_policy.max_critic_reviews`

也就是说，planner/critic 现在不只可以独立选 binding，还可以独立选 timeout 和最小 budget 语义，而不再完全继承 worker path 的 `timeout_secs` / `budget.max_steps`。

这组控制面预算也已经进入显式协议，而不再只是 runtime 内部计数器：

- `PlannerContextPacket.control_plane_budget`
- `CoordinatorObservationRecorded.control_plane_budget`
- `PlannerDecisionRecorded.control_plane_budget`

这意味着 replay / trace / resumed planner context 现在都能直接看见“这一轮 observe / plan 时还剩多少 planner rounds、多少 critic reviews，以及它们各自的 timeout 配置”。

而且这组字段现在已经不只是“看得见”。built-in `model-backed` planner 也开始真的读取它：当 `remaining_planner_rounds <= 1`，且当前请求能明确路由到 `tool` / `knowledge` / `action` 时，planner 会倾向于直接前置一个 follow-up `model` step，把“执行显式动作”与“整理结果并收束”打包进同一个 `TaskQueue`，减少对下一轮 replanning 的依赖。

这套 low-budget 行为现在也开始扩到 control observations：对于 `tool failure`、`review request`、`timeout`、`permission denied`，以及没有显式 `merge_directive` 的 delegation result，built-in planner 会在最后一轮 planning budget 下直接产出两步 `Model` queue，把“理解控制观察输入”和“完成收尾”打包进同一个 artifact，而不是继续只给一个松散的 model follow-up。

与这条 low-budget 收束策略配套，runtime 现在也把 planner round 的计费语义收紧了：只有真正产出了 `PlanningArtifact` 的 planner route，才会消耗一轮 `remaining_planner_rounds`。像 `shell:` 这类显式前缀请求触发的空 probe，如果最后只是返回 `None`，不会再提前吃掉最后一轮 control-path budget。

在这套收束策略之下，runtime 也不再对同一个 control observation 做“先 probe 一次 planner，再在下一轮 coordinator turn 里真 plan 一次”的双重规划。`permission denied`、`timeout`、`brain/tool failure`、`delegation completed` 等分支会把第一次算出来的 `CoordinatorDecision` 带进一个显式的 prepared coordinator turn，保留 trace / event 的 coordinator 边界，但不再把最后几轮 planner budget 浪费在重复 planning 上。对于 low-budget frontloaded 的 control `Model` step，如果它没有额外的 `ModelFollowUpDirective`，runtime 现在也会直接继续消费 active queue，而不是停在第一步。

这组 prepared coordinator 语义现在也进入了 trace/replay 协议：`CoordinatorObservationRecorded`、`PlannerDecisionRecorded`、`TaskQueueRecorded`、`CoordinatorPlanned` 都会显式标记 `preplanned`，`session` trace node 会把它们显示成 `prepared-observe` / `prepared-plan`，而不是继续和普通 coordinator planning 混在一起。

## Profile 装配

当前内置两个 profile 文件：

- `profiles/coding-default.json`
- `profiles/domain-blank.json`

它们固定了这些装配维度：

- `role_policy`
- `sub_agent_policy`
- `control_plane_policy`
- `planner_router_binding`
- `planner_brain_binding`
- `critic_brain_binding`
- `tool_allowlist`
- `brain_bindings`
- `budget`
- `timeout_secs`
- `result_schema`
- `permission_policy`

这些 profile 字段把“agent 如何装配”从代码硬编码提升成外部配置入口，为后续领域 agent 扩展做准备。

profile 校验会要求 `permission_policy.allowlist` 是 `tool_allowlist` 的子集。换句话说，一个工具必须先被 profile 启用，才允许进入自动批准集合；否则启动前的能力校验会直接报错，而不是等到执行时才被 permission gate 拒绝。这个约束同时在 CLI profile 构建阶段和 `AgentRuntime::start_task(...)` / `continue_session(...)` 执行入口生效，避免库调用方绕过 CLI 校验。runtime 执行入口还会对照当前 `ToolExecutor::specs()` 拒绝未知工具名，避免 profile 声明未注册工具。

`sub_agent_policy` 当前控制：

- `worker_spawn_strategy`
- `critic_review_mode`
- `max_children_per_task`

另外，queue 中被标记为 `delegatable` 的非 tool step 现在会显式进入 delegation contract：runtime 会记录 `DelegationRequested` / `DelegationCompleted`，并生成一个 child `Worker` 的 `AgentSpawned` 事件；delegation 完成后，这个结果还会继续被收成 typed observation 回流给 planner。现在 planner 也可以直接产出 `TaskStepKind::Delegation`，明确声明“这一步就是委托执行”，而不是只靠 runtime 从 `delegatable=true` 推断。delegation 的输入输出合同和 merge 策略也已经进一步结构化：`DelegationRequest` 现在会带 `result_contract`，`DelegationResult` / `DelegationObservation` 会带 `result_payload`，并且 built-in planner 会对 `DelegationResultKind` 做最小分化；`KnowledgeResult` / `ActionResult` 默认走 model merge 并以 `Append` 方式接回 parent queue，`SummaryText` / `CriticReview` 仍保持 `Replace` 风格 follow-up。这层 continuation 也已经不再只是 provider 返回 JSON 的约定：`KnowledgeProvider` / `ActionProvider` 会返回 typed response，response 内可以显式携带 `merge_directive`；现在 `ModelProvider` 也已经进入同样的 typed response 边界，不再只靠返回字符串再由 runtime 反解析 `ModelFollowUpDirective`。`ActionResult` 会尽量保留 action provider 的原始结构化输出，`KnowledgeResult` 也可以保留结构化 retrieval 结果；如果 knowledge/action response 里带了 typed `merge_directive`，planner 会优先接受这份 directive，直接把 parent queue 改写成新的显式 steps，而不是一律退回 model merge。当前这仍然不是独立 child session 生命周期。

也就是说，profile 现在可以直接声明：

- 当前任务是否允许派生 worker
- 失败后是否需要 critic 介入
- 一个任务最多允许产生多少个子 agent
- resumed coordinator 默认使用哪种 `planner_router_binding`
- planner / critic 分别使用哪个 model-capable binding
- planner / critic 各自的 timeout 和 budget

当前内置 router 选择有：

- `heuristic`
- `model-backed`
- `disabled`

当前内置 brain binding 选择有：

- `model.stub`
- `knowledge.placeholder`
- `action.placeholder`

CLI 在启动 runtime 前会先通过统一的 capability registry 校验 profile：

- planner router binding 必须可解析
- brain bindings 必须全部注册
- 配置错误会在 session 启动前直接失败，而不是拖到执行中途

worker 当前对 profile binding 的消费方式是：

- 工具前缀输入走 tool path
- 非工具前缀输入优先走 model provider path
- `knowledge:<query>` 显式走 knowledge provider path
- `action:<name>:<json>` 显式走 action provider path
- 只有 profile 没有 model binding 时，才回退到 placeholder tool path

当前 heuristic planner 也已经能把一部分自然语言请求改写成这些显式路径：

- `look up ...` / `research ...` / `recall ...` -> `knowledge:...`
- `run action ...` / `invoke action ...` / `trigger action ...` -> `action:...:{}`

当前 `model-backed` planner 会先读取：

- `tool_allowlist`
- `brain_bindings`
- `result_schema`
- resumed planner prompt

然后再通过绑定到 profile 的 `model provider` 生成结构化 `PlanDecision`，决定是否改写为 tool / knowledge / action path，或者保留 model path。

当前 `PlanDecision` 至少包含：

- `path`
- `instruction`
- `reason`
- `confidence`
- `payload`

当 planner 真正产出结构化决策时，runtime 现在也会把它单独落成 `PlannerDecisionRecorded` 事件，而不是只把结果压缩成 `CoordinatorPlanned` 的文本字段。

同一条 planner 决策现在还会分配一个 `PlanningTraceId`，并透传到后续事件，例如：

- `PlannerDecisionRecorded`
- `CoordinatorPlanned`
- `ToolCallRequested` / `ToolCallStarted` / `ToolCallCompleted` / `ToolCallFailed`
- `MessageMerged`
- `StatusAnswerRecorded`

当工具失败进入 control-path replanning 时，`ToolFailureObservation` 也会携带 typed failure metadata：

- `tool_name`
- `error_kind`

这两个字段会随 planner context / trace detail replay 一起保留，旧事件缺字段时仍按 `None` 兼容解析。trace summary 仍只保存轻量 outcome，例如 `tool_failed`；如果要区分 `Validation`、`ExecutionFailed`、`Timeout`，应查看 trace detail 中的 typed observation，而不是解析错误文案。

`session` 层现在还会在写入事件时同步维护一个按 session 落盘的 trace summary 索引：

- `trace-summaries/<session-id>.json`

这个索引保存的是 summary/query 所需的轻量字段，而不是完整事件链：

- `trace_id`
- `request`
- `path`
- `plan_control_kind`
- `instruction`
- `outcome`
- `observation_count`
- `resume_count`
- `resume_provenance`
- `resume_confirmation_source`
- `resume_stop_reason`
- `dominant_resume_stop_reason`
- `dominant_resume_confirmation_pattern`
- `planner_rounds_consumed`
- `non_consuming_resumed_count`
- `status_answer_count`
- `resumed_append_count`
- `event_count`
- `last_updated_at_ns`

这样 `xagents-cli trace <session-id>` 不需要每次都先全量扫描事件流才能列出有用摘要；如果旧 session 还没有这个索引文件，或者这个派生索引文件损坏，`session` crate 仍然会回退到事件流重建 summary，保持兼容。

`xagents-cli trace` 现在还支持直接基于这个索引做最小筛选和排序：

```bash
xagents-cli trace <session-id> --path knowledge
xagents-cli trace <session-id> --outcome message_merged
xagents-cli trace <session-id> --sort recent
xagents-cli trace <session-id> --sort events
xagents-cli trace <session-id> --sort stop-aware-outcome
```

其中：

- `--path` 支持 `tool | model | knowledge | action`
- `--outcome` 目前按 summary 中的原始 outcome 字符串过滤
- `--sort recent` 会按索引里的最近活跃顺序倒序展示
- `--sort events` 会按 trace 事件数从高到低排序
- `--sort stop-aware-outcome` 会把 `repeated-continuation-preserving-stop`、`history-based-clean-stop` 和普通 / unknown outcome 分层展示，便于先看最需要诊断的 repeated-stop traces

同一套查询边界现在也已经固化到 `session` crate 的 query API 里，并暴露了一个最小跨 session 搜索入口：

下面的高级示例使用已安装 binary 名 `xagents-cli`。如果你在源码树内直接运行，可以把它替换成 `cargo run -p xagents-cli --`。

```bash
xagents-cli trace-search --path knowledge --outcome message_merged --sort recent --limit 20
```

当前 `trace` / `trace-search` 都支持同一套 summary query 参数。可以按用途理解：

- 基础筛选：`--path`、`--outcome`、`--plan-control-kind`
- resume 语义筛选：`--resume-provenance`、`--resume-confirmation-source`、`--resume-stop-reason`
- dominant resume 语义筛选：`--dominant-resume-stop-reason`、`--dominant-resume-confirmation-source`、`--dominant-resume-confirmation-control-kind`
- 计数区间筛选：`--planner-rounds-consumed-min/max`、`--non-consuming-resumed-min/max`、`--status-answer-min/max`、`--resumed-append-min/max`
- 时间窗口筛选：`--updated-after-ns`、`--updated-before-ns`
- 分页排序：`--offset`、`--limit`、`--sort`
- 聚合输出：`--group-by`、`--bucket-size-ns`、`--top-groups-limit`

其中 `--group-by` 支持单维和复合分析轴，例如：

- `path`
- `outcome`
- `stop-aware-outcome`
- `plan-control-kind`
- `resume-stop-reason`
- `dominant-resume-stop-reason`
- `dominant-resume-confirmation-pattern`
- `resumed-append-state`
- `path-outcome`
- `path-plan-control-kind`
- `outcome-plan-control-kind`
- `path-outcome-plan-control-kind`
- `path-outcome-dominant-resume-confirmation-pattern`
- `path-outcome-resumed-append-state`

其中 `trace-search` 额外支持一组 baseline 时间窗口参数，用于趋势比较：

- `--compare-updated-after-ns`
- `--compare-updated-before-ns`

其中 `trace-search` 会遍历 state 目录下所有已知 session，汇总匹配到的 trace summary，再按 query sort 返回分页结果。
计数区间和时间窗口参数会在 CLI 边界校验：`*-min` 不能大于对应的 `*-max`，`--updated-after-ns` 不能大于 `--updated-before-ns`，baseline 的 `--compare-updated-after-ns` 也不能大于 `--compare-updated-before-ns`。

为了让 `recent` 在跨 session 查询里更稳定，`PlanningTraceSummary` 现在还会持久化一个 `last_updated_at_ns` 字段。新写入的 summary 会在事件追加时更新时间戳；旧 session 如果只有 event log 或旧版 summary 文件，`session` crate 会在恢复时基于文件修改时间和事件顺序补出一个回退时间轴。

`trace-search` 结果现在还会直接附带聚合统计：

- `sessions`
- `matched_sessions`
- `total`
- `offset`
- `returned`
- `stats.planner_rounds_consumed_total`
- `stats.consuming_traces`
- `stats.non_consuming_resumed_total`
- `stats.non_consuming_resumed_traces`
- `stats.status_answer_total`
- `stats.status_answer_traces`
- `stats.plan_control_kind_counts`
- `stats.resume_provenance_counts`
- `stats.resume_confirmation_source_counts`
- `stats.resume_stop_reason_counts`
- `stats.dominant_resume_stop_reason_counts`
- `stats.dominant_resume_confirmation_pattern_counts`
- `stats.stop_aware_outcome_counts`
- `stats.resumed_append_total`
- `stats.resumed_append_traces`
- `stats.resumed_append_state_counts`
- `stats.path_counts`
- `stats.outcome_counts`
- `stats.grouped_counts`
- `stats.time_buckets`
- `stats.bucket_size_ns`
- `stats.top_groups_limit`

CLI 会把这些统计打印出来，便于先看 query 命中结构，再决定是否展开具体 trace。`plan_control_kind` 现在也已经进入 summary/query/aggregate 主路径，所以像 `FrontloadedFollowUp`、`DelegationStep`、`ResumedStatusFollowUp` 这类控制语义，不必再打开 trace detail 才能看见。

对于 trace detail 中的 `resume-append-plan`，summary/query 现在也有了正式计数位：`trace_resumed_appends`、`--resumed-append-min`、`--resumed-append-max`，以及 `resumed-append-plans` 排序。也就是说，`Append` 型 resumed confirmation 不再只能靠点开节点细看，而是已经能直接按“这条 trace 命中过几次 resumed append”来筛选和排序。

如果你想继续看分布而不是只看计数，`trace-search` 现在还可以把 resumed append 压成离散状态：

- `none`
- `single`
- `multiple`

并支持按这些状态做 group-by，例如：

```bash
xagents-cli trace-search --group-by resumed-append-state
xagents-cli trace-search --group-by path-outcome-resumed-append-state
```

同时，这组状态现在也已经进入 aggregate/comparison 主路径，会像其他正式分析维度一样给出：

- `stats_resumed_append_state_<state>`
- `baseline_stats_resumed_append_state_<state>`
- `delta_resumed_append_state_<state>`

如果你只想看某个时间窗口内的 trace，可以直接用纳秒时间戳过滤：

```bash
xagents-cli trace-search --updated-after-ns 1712800000000000000 --updated-before-ns 1712890000000000000
```

如果你想看分组后的命中结构，可以加一个或多个 `--group-by`：

```bash
xagents-cli trace-search --group-by path --group-by outcome
xagents-cli trace-search --group-by plan-control-kind
xagents-cli trace-search --group-by stop-aware-outcome
xagents-cli trace-search --group-by dominant-resume-stop-reason
xagents-cli trace-search --group-by dominant-resume-confirmation-pattern
xagents-cli trace-search --group-by resumed-append-state
xagents-cli trace-search --group-by path-plan-control-kind
xagents-cli trace-search --group-by outcome-plan-control-kind
xagents-cli trace-search --group-by path-outcome-plan-control-kind
xagents-cli trace-search --group-by path-outcome-dominant-resume-confirmation-pattern
xagents-cli trace-search --group-by path-outcome-resumed-append-state
xagents-cli trace-search --group-by path-outcome
```

这里列的是常用入口和主线复合维度，不是完整枚举。完整的 `--group-by` 取值以 `xagents-cli trace-search --help` 输出为准；README 不继续展开所有 path / outcome / resume / control 组合，避免把查询文档变成笛卡尔积清单。

当前 `grouped_counts` 里常见的 key 形态包括：

- `path:<name>`
- `outcome:<name>`
- `plan_control_kind:<name>`
- `stop_aware_outcome:<name>`
- `resume_stop_reason:<name>`
- `dominant_resume_stop_reason:<name>`
- `dominant_resume_confirmation_pattern:<name>`
- `resumed_append_state:<state>`
- `path:<name>|outcome:<name>`
- `path:<name>|plan_control_kind:<name>`
- `outcome:<name>|plan_control_kind:<name>`
- `path:<name>|outcome:<name>|plan_control_kind:<name>`
- `path:<name>|outcome:<name>|dominant_resume_confirmation_pattern:<name>`
- `path:<name>|outcome:<name>|resumed_append_state:<state>`

如果你要做长期分析，可以进一步打开时间分桶和 top-N 聚合：

```bash
xagents-cli trace-search --bucket-size-ns 60000000000 --group-by path-outcome
xagents-cli trace-search --group-by outcome --top-groups-limit 5
```

其中：

- `--bucket-size-ns` 会把 `last_updated_at_ns` 按固定窗口切桶，并在 `stats.time_buckets` 中返回 `start-end` 形式的 bucket key；这个值必须大于 `0`
- `--top-groups-limit` 会把 `path_counts`、`outcome_counts`、`plan_control_kind_counts`、各类 resume / stop typed counts、`grouped_counts` 和 `time_buckets` 都裁成按频次排序后的 top N

如果你要比较两个时间窗口，可以直接把当前窗口和 baseline 窗口一起传给 `trace-search`：

```bash
xagents-cli trace-search \
  --updated-after-ns 1712890000000000000 \
  --updated-before-ns 1712976400000000000 \
  --compare-updated-after-ns 1712803600000000000 \
  --compare-updated-before-ns 1712890000000000000 \
  --group-by path
```

当前返回里会额外带：

- `baseline_stats.*`
- `delta_path_*`
- `delta_outcome_*`
- `delta_plan_control_kind_*`
- `delta_resume_provenance_*`
- `delta_resume_confirmation_source_*`
- `delta_stop_aware_outcome_*`
- `delta_resume_stop_reason_*`
- `delta_dominant_resume_stop_reason_*`
- `delta_dominant_resume_confirmation_pattern_*`
- `delta_resumed_append_state_*`
- `delta_group_*`
- `delta_bucket_*`

其中 `baseline_stats.*` 会镜像当前窗口的主要 `stats_*` 口径，包括 `baseline_stats_status_answer_total` 和 `baseline_stats_status_answer_traces` 这类 status-answer 统计；`delta_*` 则只表达当前窗口相对 baseline 的差值。

这些 delta 的含义是：

- `current_window_count - baseline_window_count`

## 推荐阅读顺序

如果你要继续推进这个仓库，建议先读：

1. `notes/rust-port-plan.md`
2. `notes/rust-port-architecture.md`
3. `notes/claude-code-best-breakdown.md`
4. `notes/openclaw-breakdown.md`
5. `AGENTS.md`

## 下一步方向

当前最合理的后续工作是：

1. 继续把 coordinator/worker 回合闭环往 Claude Code 风格收紧，例如多步 replan、停止条件和恢复策略
2. 给 `model-backed` planner 接入真实 model provider，让 `planner_model.plan(...)` 或 typed `PlannerArtifact` 输出替换当前默认的 `model.stub`
3. 接入真实 model / knowledge / action adapters，并继续区分 provider 实例生命周期
4. 再把当前规则驱动 compaction 升级为更真实的 summarize / history trimming 策略
5. 之后再考虑把分析查询能力挂到单独 endpoint，而不是继续占 runtime 主线

## Coordinator Loop

当前 runtime 已经不再只做“单次 planner 路由 -> 单次 worker 执行 -> 结束”。

对于成功的外部执行结果：

- tool success
- knowledge success
- action success

coordinator 现在会读取结果摘要，再决定是否安排下一次 worker turn。这样执行链更接近 Claude Code 风格的：

- plan
- execute
- observe
- replan

而不是“工具一跑完就直接收尾”。

默认实现里，显式 `model` 成功仍然视为当前回合的自然收束点；外部能力结果才会默认触发继续规划。这是为了先把“工具/外脑观察后继续推进”的主链补齐，同时避免 model-only 回合无条件自旋。

默认 planner 现在也能识别这类 follow-up 输入，而不只是测试替身能跑。对于类似：

```json
{"kind":"tool","originating_request":"...","tool_name":"shell","result_summary":"..."}
```

heuristic / model-backed planner 都会把它当成“外部结果后的继续规划请求”，默认转回 model follow-up，而不是把它误判成一个已经带前缀的显式工具命令。

旧的多行文本 observation 仍然兼容，但新的主协议已经是 JSON-first 的 `ExternalObservationRequest`。同样地，失败和审查分支现在也开始使用 typed observation：

- `ToolFailureObservation`
- `ReviewObservation`
- `DelegationObservation`

当 profile 不要求 `critic` 审查时，runtime 现在也会尝试把 `ToolFailureObservation` 重新交给 planner 做一次 failure-aware follow-up，而不是默认直接停在失败分支。

同样地，当 profile 要求 review，但 `critic` 因为 child budget / depth 约束无法参与时，`ReviewObservation` 现在也会回落到 planner follow-up，而不是被静默丢掉。

对于 delegation，runtime 现在也会在 child step 完成后把 `DelegationCompleted` 进一步包装成 `DelegationObservation`，再走一次 delegation-aware follow-up。这样 parent queue 的下一步不再只能依赖 memory/history，而是可以直接建立在刚刚完成的 delegation result 上。

对于 `permission deny`，runtime 现在也会在 planner 给得出恢复动作时继续走 deny-aware follow-up，而不是把审批拒绝一律当成硬终止。

对于 `timeout`，runtime 现在也会在 policy 允许且 planner 给得出恢复动作时继续走 timeout-aware follow-up，而不是把超时一律当成最终终止。

对于 `critic review`，runtime 现在会优先通过绑定的 `model provider` 生成审查结果，再把它结构化回流给 coordinator；默认 planner 只记录这次审查、不强行继续，只有明确给出新动作时才会进入 critic-aware follow-up。

planner 现在看到的也不再只是零散 observation JSON，而是统一的 `PlannerContextPacket`：里面会带上逻辑 request、originating request、强类型 `PlannerObservation`，以及当前剩余 step/tool budget、worker timeout、critic mode 和显式 `control_plane_budget`。`PlannerDecisionRecorded.request` 也会原样落这个 packet，保证回放和审计看到的是 planner 的真实输入，而不是某层临时拼出来的字符串。

这个 packet 现在还会显式带上 `status_answer_count`、`resume_provenance_history`、`resume_confirmation_source_history`、`plan_control_kind_history`，以及顶层的 `dominant_resume_confirmation_pattern` 和 `dominant_resume_stop_reason`；而且 `PlannerObservation::ResumedInput` 自身也会携带同名字段，不再要求 planner 或 replay 逻辑自己去解析 `memory_packet` 才知道“这个 resumed session 已经连续答过几次状态问题”、“之前的恢复确认属于哪种 source”、“最近主要命中过哪些 typed control path”，以及“这条恢复链当前更像是哪类 stop-aware confirmation”。built-in `model-backed` planner 也会直接消费这组恢复观察信号：当 observation 是 `ResumedInput`，且已经出现过 status answer 时，像 `then what` / `what now` 这类模糊追问会被保守地识别成“继续状态 follow-up”；而弱 resumed confirmation 在缺少 provenance/source history 时，可以回退到 `plan_control_kind_history` 和 `dominant_resume_stop_reason` 做 typed fallback；一旦存在 `dominant_resume_confirmation_pattern`，runtime / planner 还会优先按这条顶层模式来分流 `HistoryBased` 与 `LowBudget` 的恢复确认语义，避免混合历史下的误判。

runtime 侧现在也开始利用这条信号做更窄的 low-budget continuation：如果用户刚通过 resumed status-check 看过当前进度，然后在 planner budget 已经很低的情况下只回一句 `go ahead` / `continue then` / `那就继续` 之类的确认词，runtime 会把它当成“按刚才那条状态说明继续执行”，直接恢复 active queue，而不是再让 planner 为这类低信息量确认词做一次重解释。

planner 的输出现在也不再只是单个 `PlanDecision`，而是一个 queue-aware `PlanningArtifact`：里面会带主决策、`TaskQueue`、goal、done_condition 和 replan_reason。当前 runtime 仍保持线性执行，每轮只消费 queue 里的一个 step，但事件流已经会显式落盘：

- `TaskQueueRecorded`
- `TaskStepStarted`
- `TaskStepCompleted`
- `TaskStepFailed`

其中 `PlanningArtifact` 本身现在已经把 `queue_update_action` 提升成顶层字段，`TaskQueueRecorded` 也会同步记录这个动作，明确这次 queue 更新是 `Append`、`Replace`、`Resume` 还是 `Stop`。这样 trace / replay 看到的不只是“队列长什么样”，还能直接看出 coordinator 是在替换当前工作队列，还是在现有队列后面追加步骤。

同一轮里，`PlanDecision` 也开始携带 typed `control` 元数据。像 `frontloaded follow-up`、`delegation merge`、`resumed status follow-up`、`history-based resumed confirmation` 这些原来主要靠 `payload.kind` 区分的路径，现在已经有独立的 `PlanControlKind` 和对应字段。session trace detail 会直接展示这些 typed control hints，而 `PlanningTraceSummary` / `trace-search` 现在也能直接按 `plan_control_kind` 过滤、排序和聚合，不需要再从 payload 或 detail 节点里反推控制语义。

如果同一个 `PlanningArtifact` 里本来就有多个 `Planned` steps，runtime 现在会把它们收进显式 active queue state：当前 step 成功后，后续 queue step 会直接继续消费，哪怕中间经过的是 `model` step，也不需要先回 planner 重新生成下一步。只有 queue 用完，或者遇到 failure / deny / timeout / review 这类控制分支时，才重新进入 replan。

这条 active queue 语义现在也已经和 control-plane budget 连起来了：低剩余 planner budget 时，planner 会主动把一个结果整理型 `model` step 前置进 queue。这样最后一轮 planning 不只是在“选下一步”，而是在“提前铺好收尾路径”。

另外，coordinator 在真正调用 planner 前，现在也会单独落一条 `CoordinatorObservationRecorded` 事件。这样 replay / 审计可以直接看到 observe 阶段输入本身，不需要等到 `PlannerDecisionRecorded` 再从 request packet 反推。并且这两条事件现在都会带上同一轮的 `control_plane_budget` snapshot，所以 trace 可以直接回答“planner 做出这次决策时还剩几轮规划 / 审查额度”。

`session`/`trace` 这一层也已经跟上了这条变化：`CoordinatorObservationRecorded` 现在会带上 trace id 进入 planning trace，trace summary 里也会额外统计 `trace_observations`。这样 `xagents-cli trace` 展示的不再只是 decision 和 execution，还能直接看出一条 trace 里 observe 节点有多少个。

trace detail 视图也不再只是逐条打印原始事件 JSON，而是先把每个 trace event 归成显式 node：

- `CoordinatorObservationRecorded` -> `observe`
- `PlannerDecisionRecorded` / `TaskQueueRecorded` / `CoordinatorPlanned` -> `plan`
- `TaskStepStarted` -> `step-start`
- `TaskStepCompleted` / `TaskStepFailed` -> `step-complete`
- `ToolCall*` -> `execute`
- `MessageMerged` / `StatusAnswerRecorded` -> `merge`

这样 `xagents-cli trace <session-id> <trace-id>` 会先给出更接近 Claude Code 风格心智模型的 `observe -> plan -> step-start -> execute -> step-complete -> merge` 序列，再由需要的人继续往下追具体事件。

当前 `observe` / `plan` node summary 里也会直接显示：

- `planner_left=<n>`
- `critic_left=<n>`
- `planner_timeout=<secs>`
- `critic_timeout=<secs>`

这样 CLI trace detail 至少已经能把控制面预算变化显式露出来，不必再靠人去反推 profile 配置和 runtime 内部计数。

runtime 还保留了一层更保守的停止策略：

- worker 会同时保留 `prompt` 和 `source_request`
- 初始/恢复路由时，`source_request` 代表上层用户请求
- follow-up 重新规划出来的新 worker turn，则把自己的执行 prompt 记成新的 `source_request`

这样 coordinator 在观察 `tool / knowledge / action` 结果时，第一次 follow-up 看到的还是上层请求，不会过早被 `knowledge:...` / `shell:...` 这种低层前缀截断；但一旦已经进入下一层执行，又不会因为一直拿着同一个原始请求而自旋。

对于 `model` 成功回合，runtime 现在采用显式 directive 策略：

- 普通自然语言 model 回合默认收束
- 只有当这个 model 回合是在处理 `continue after ... result` 这类外部结果 follow-up，并且输出能解析成 `ModelFollowUpDirective` 时，coordinator 才会继续派发下一次 worker turn
- 当前 directive 已升级成 queue-aware JSON-first 约定：`{"action":"Replace","steps":[...],"summary":"..."}`；旧的 `next: ...` / `continue with: ...` 文本行仍作为兼容回退，并会被转换成单 step queue

这让当前 placeholder 阶段的多步闭环保持可控，也为后面接真实模型时的结构化 observation contract 预留了稳定边界。
