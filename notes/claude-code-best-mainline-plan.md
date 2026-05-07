# `claude-code-best` 主线对齐执行计划

## 状态

这是当前 `xagents` 对齐 `claude-code-best` 的唯一主线执行计划。

近期临时审计文档已经收敛到本文，不再继续维护多份平行计划。后续每完成一个执行项，就在本文对应 checklist 打勾，并在同一提交里补对应 `tutorials/commit/NNNN-*.md`。

## 目标

先对齐 `claude-code-best` 的 runtime 主链，而不是继续深挖 `protocol/schema` 下游整理。

本阶段只看四条主线：

- turn / query loop 的执行组织
- tool orchestration 是否完整进入事件流
- session / resume 是否是一等 runtime 能力
- compaction 是否真正进入行为链

不追求：

- CLI 表层命令完全兼容
- 完整 TUI / REPL 复刻
- 插件市场
- 新的 `protocol/schema` 纯清理

## 当前结论

### 已确认

- `Run` 和 `Continue` 已经统一进入 `runtime::run_session(...)`。
- `Resume` 当前仍是只读恢复入口，不会继续进入 planner / worker / merge 主链。
- 工具调用已经进入主事件流：request / approval / start / stdout / completed / failed / merge / replan 都有主路径。
- Compaction 已经不是纯 persistence：latest compaction 会影响 active window、`ResumedContext`、planner prompt、memory packet 和 active queue restoration。

### 当前主线状态

Phase 1-6 已经完成第一轮 `claude-code-best` runtime 主线收口：

- `Run` / `Continue` 统一进入 runtime 主循环，`Resume` 明确保持只读恢复入口。
- compaction 已经从纯 persistence 进入行为链：运行中 checkpoint、latest compaction、`ResumedContext`、planner prompt、memory packet 和 active queue restoration 已闭环。
- tool orchestration 已经通过现有 typed event / planner observation / trace replay surface 完成主链验证，本轮没有新增下游契约。
- streaming tool execution 已经行为化：`ToolSpec.streaming` 会驱动 runtime 写入增量 `ToolCallStdoutChunk`，不再只是 schema 声明。
- query recovery 已经有 typed failure class：tool execution、timeout、model failure、planner exhaustion、budget exhaustion 不再只能靠 outcome 字符串区分。
- same-process runtime control visibility 已经进一步收口：除了 live attach admission 和 pending approval inspection 之外，现在还可以按 `session_id` 一次性拿到当前 control boundary 的统一 typed inspection；但这仍然不是 CLI attach/reconnect 或 bridge protocol。
- Phase 33-35 的基础层已经基本闭环：runtime command 首条竖切片、transport-neutral control request foundation、post-turn hook / generation-scoped command queue，以及 top-level same-process control family 都已经落地。
- same-process reconnect / pending approval / session control 的 runtime-only typed surface 现在视为“已收口基础设施”，后续不再按局部 helper 惯性继续扩；只有当更高层 command runtime、transport control plane 或 richer orchestration 需要时，才继续往上接。

下一阶段不再沿 `protocol/schema` 惯性推进；只有当新的 runtime/session/tool 主线行为需要 first-class contract 或用户可见入口时，才进入被动配套层。

## 执行 Checklist

### Phase 0: 主线重新对齐

- [x] 写入主线 drift 审计，明确暂停继续扩展 `protocol/schema` 纯清理线。
- [x] 写入可执行三包对齐计划，固定 query / tool / compaction 的优先级。
- [x] 审计 query / turn loop，确认 `Run` 与 `Continue` 已统一，`Resume` 仍是只读恢复入口。
- [x] 审计 tool orchestration，确认工具链已进入事件流闭环。
- [x] 审计 compaction / resume 行为边界，确认 compact memory 已进入行为消费链。
- [x] 收敛计划文档为本文，删除近期重复的临时审计/计划文档。

完成标准：

- `notes/` 下只保留本文作为当前主线执行计划。
- 长期参考文档仍保留：`rust-port-plan.md`、`rust-port-architecture.md`、`claude-code-best-breakdown.md`、`openclaw-breakdown.md`。

### Phase 1: 运行中 Compaction Checkpoint

- [x] 在 `runtime` 主循环中增加受 `CompactionHook` 控制的运行中 checkpoint。
- [x] 避免重复 compact 同一事件窗口。
- [x] 保持默认 `NoopCompactionHook` 行为不变。
- [x] 复用现有 `CompactionRequested -> write_compaction -> CompactionCompleted` 事件/落盘语义。
- [x] 补 runtime 测试：多 turn session 在 finalize 前能写出 compaction。
- [x] 补 resume 测试：运行中 compaction 生成的 memory packet 能被 `resume_context` 和 planner prompt 消费。
- [x] 补中文教程并提交。

完成标准：

- 长 session 不必等到 `finalize_session(...)` 才能产生 compaction。
- `resume_context` 能消费运行中 checkpoint 的 latest compaction。
- 不改变默认 noop 行为。

建议验证：

```bash
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
```

### Phase 2: Resume / Continue 入口模型收口

- [x] 明确 `resume` 是否长期保持只读入口。
- [x] 如果保持只读，文档和 CLI help 要明确：恢复后继续执行必须走 `continue`。
- [x] 如果要统一入口，先设计 runtime API，不直接在 CLI 里硬拼执行。
- [x] 补测试覆盖恢复态如何重新进入 `run_session(...)`。
- [x] 补中文教程并提交。

完成标准：

- `Resume` 与 `Continue` 的职责不再含糊。
- 恢复态进入主循环的路径有明确 API 和测试，而不是 CLI 层隐式拼接。

建议验证：

```bash
cargo test -p xagents-runtime --lib
cargo test -p xagents-cli --no-run
cargo fmt --check
```

### Phase 3: Tool Orchestration 后续控制信号

- [x] 先确认是否存在具体工具语义需要成为控制信号。
- [x] 只有当 runtime/planner 需要消费该语义时，才新增 typed field。
- [x] 不为“trace 更漂亮”单独扩 schema / group-by。
- [x] 补对应 runtime/session 测试。
- [x] 补中文教程并提交。

完成标准：

- 工具语义扩展必须服务 runtime 行为，不做纯展示维度扩张。

建议验证：

```bash
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
```

### Phase 4: 被动配套层

- [x] 只有主线行为新增 first-class contract 后，才更新 `protocol/schema`。本轮 explorer audit 已确认 Phase 1-3 的 runtime / session / tool surfaces 够用，Phase 4 只做 closeout，不再补下游契约。
- [x] 只有主线行为需要用户入口或可见性后，才更新 `cli` / README。本轮没有新增可见性需求，现有 CLI / README 已覆盖 Phase 1-3 的暴露面。
- [x] 每次配套更新必须在提交说明里写明对应的主线行为来源。本轮 closeout 已把“来源于已落地主线行为”写回计划和教程，后续继续沿用这个约束。
- [x] 补中文教程并提交。本轮新增 `0426` 教程，专门说明为什么没有继续扩展 downstream schema/query。

完成标准：

- `protocol/cli` 不再作为主线第一落点。
- 所有配套层改动都能反向指向已落地的 runtime/session/tool 行为。
- Phase 4 已完成收口，不再对 `protocol/schema`、`cli`、README 做无主线来源的扩张。

### Phase 5: Streaming Tool Execution 行为化

- [x] 让 runtime 对标记为 `streaming: true` 的 tool 具备真实增量 stdout 事件，而不是等工具结束后一次性写入单个 chunk。
- [x] 保持非 streaming tool 的现有 buffered `execute(...)` 路径不变。
- [x] shell tool 至少能按 stdout 行或 chunk 产生多个 `ToolCallStdoutChunk`，并在完成后写入最终 `ToolCallCompleted`。
- [x] 覆盖超时 / 失败时已经写出的 stdout chunk 不丢失。本轮覆盖失败前 chunk 保留；超时沿用 dropped future / kill-on-drop 机制，后续如新增 cancel state 再单独扩。
- [x] 补 runtime / tools 测试。
- [x] 补中文教程并提交。

完成标准：

- `ToolSpec.streaming` 不再只是声明字段，runtime 行为会消费它。
- trace / replay 能看到 tool 执行过程中的增量输出顺序。
- 不为 streaming 单独扩 `protocol/schema`，除非现有 `ToolCallStdoutChunk` 事件无法表达行为。

建议验证：

```bash
cargo test -p xagents-tools --lib
cargo test -p xagents-runtime --lib
cargo fmt --check
```

### Phase 6: Query Recovery / Failure Class 边界

- [x] 审计当前 runtime 对 timeout、tool failure、planner exhaustion、model failure 的处理是否仍然混在同一条 fallback 路径里。
- [x] 按 failure class 写成明确恢复状态或 coordinator observation，而不是只靠字符串 outcome。
- [x] 至少覆盖 prompt-too-long / timeout / max-output 类似边界中的一个可测试替代物。本轮覆盖 timeout，并保留 prompt-too-long / output-limit 作为后续 reactive compact / output continuation 的独立 recovery class。
- [x] 补中文教程并提交。

完成标准：

- runtime 可以解释“为什么恢复或停止”，而不是只记录“失败了”。
- 后续 planner / session replay 能消费 typed failure class。
- 本轮不扩 query/group-by/CLI，也不做 protocol-only helper / registry 清理。`RecoveryClass` 作为 core contract 会被 schema 导出自然反映；只有当用户入口需要按 recovery class 搜索或聚合时，才进入被动配套层。

### Phase 7: Approval Suspend / Resume 状态机

- [x] 把 permission path 从二元 allow/deny 推进到可等待 approval 的 suspended state。本轮先覆盖 allowlisted-but-not-auto-allowed tool 的 pending boundary。
- [x] 让 `ExecutionState::WaitingForApproval` 成为真实 runtime 状态，而不是只存在于事件状态机里。本轮已让 runtime 写入 waiting snapshot 并返回 `SessionHandle.state=WaitingForApproval`。
- [x] 让 session / resume 能从完整事件流恢复 pending approval，而不是依赖 active window 或 snapshot state。
- [x] 支持 approval 后继续执行同一个 tool call，denial 后仍进入现有 replan path。
- [x] 补中文教程并提交。

完成标准：

- human-in-the-loop approval 不需要伪装成一次失败或重新发起任务。
- session / resume 能恢复 pending approval 边界。

### Phase 8: Compaction Boundary Reconstruction

- [x] 在已有 checkpoint 基础上，审计 compact boundary 之后需要重建的 tool / agent / skill / memory attachment。本轮通过 subagent 审计确认两个缺口：pending approval 需要 snapshot fallback；`tool_findings` / `delegation_history` 仍需要结构化 runtime 消费。
- [x] 明确哪些 attachment 属于 runtime 行为输入，哪些只是 UI / docs 层展示。本轮把 `tool_findings` / `delegation_history` 接入 resumed status answer，作为 runtime 行为输入；query/aggregate/CLI 展示仍保持被动配套层。
- [x] 先补最小 boundary metadata / resume reconstruction 测试，再决定是否需要新增 contract。本轮不新增 contract，先让 `SessionSnapshot.pending_approval` 成为 compact/truncated 边界后的恢复来源。
- [x] 让 compact memory 中的 `tool_findings` / `delegation_history` 至少有一个结构化 resumed runtime consumer，而不是只出现在 prompt 文本里。
- [x] 补中文教程并提交。

完成标准：

- compaction 不只是压缩事件窗口，还能稳定恢复下一轮 runtime 所需的边界上下文。
- 任何新增 contract 都必须反向指向 runtime/session 行为消费点。

### Phase 9: Interrupt / Cancel Runtime Boundary

- [x] 对照 `claude-code-best` query loop 的 abort / interrupt 边界，确认 `xagents` 已有 `ExecutionState::Cancelled` 但缺少对应事件和 runtime API。
- [x] 新增 typed `SessionCancelled` event，让 cancelled 不再只能伪装成 failed / timed out。
- [x] 新增最小 runtime `cancel_session(...)` API，先覆盖可持久化 session 的取消边界。
- [x] 取消 pending approval 后，resume 不得复活等待审批的 tool call。
- [x] 补中文教程并提交。

完成标准：

- 用户级中断有 typed session boundary，而不是靠字符串 outcome。
- pending approval / resume 能正确观察 cancelled 终态。
- 本阶段不声称已支持实时抢占正在运行的 tool future；真正的 abort signal / kill running process 作为后续独立阶段。

### Phase 10: Cancelled Session Re-entry Guard

- [x] 审计 `continue_session(...)` 是否会绕过 cancelled snapshot 重新进入 runtime 主循环。
- [x] 让 `ExecutionState::Cancelled` 成为不可 continue 的硬终态。
- [x] 保持 completed / failed / timed-out session 的既有 continue 语义不变，本轮只守取消边界。
- [x] 补 runtime 回归测试。
- [x] 补中文教程并提交。

完成标准：

- cancel 不只是一个可见状态，还会阻止后续 `continue_session(...)` 重新执行。
- 后续如果要恢复 cancelled session，必须新增显式 reopen / fork 语义，不能复用普通 continue。

### Phase 11: Idempotent Cancel Control Boundary

- [x] 审计重复 `cancel_session(...)` 是否会污染事件流。
- [x] 已取消 session 再次 cancel 时直接返回既有 cancelled handle，不追加第二个 `SessionCancelled`。
- [x] 保留第一次取消原因和 final output，避免后续控制消息覆盖原始 interrupt 边界。
- [x] 补 runtime 回归测试。
- [x] 补中文教程并提交。

完成标准：

- 外部控制面重复发送 cancel 不会改变 session 历史。
- cancel 语义从“追加一个状态”收紧为“幂等的终态转换”。

### Phase 12: Cancel Interruptible-State Guard

- [x] 审计 `cancel_session(...)` 是否会把 completed / failed / timed-out session 事后改写成 cancelled。
- [x] 仅允许非终态 session 进入 cancel；已 cancelled 保持幂等返回。
- [x] completed / failed / timed-out session cancel 返回明确错误。
- [x] 补 runtime 回归测试。
- [x] 补中文教程并提交。

完成标准：

- cancel 表示用户中断正在进行或等待中的 session，不是重写历史终态。
- cancelled 仍保持幂等；其它终态不会被覆盖。

### Phase 13: Cancelled Approval Boundary Guard

- [x] 审计 cancelled session 上 approve / deny pending tool call 的错误语义。
- [x] cancelled session 的 approve / deny 直接返回明确 cancelled 错误，而不是模糊的 no pending approval。
- [x] 复用 existing pending approval lookup 边界，不新增 API。
- [x] 补 runtime 回归测试。
- [x] 补中文教程并提交。

完成标准：

- cancel 后的外部 approval / denial 控制消息不会产生误导性错误。
- cancelled 仍然优先于 pending reconstruction。

### Phase 14: Runtime Timeout Abort Boundary

- [x] 对照 `claude-code-best` abort / interrupt 主链，确认本轮不引入实时 running task registry。
- [x] 在 runtime 层验证已有 timeout wrapper 会 drop shell execution future，并触发 tools 层 `kill_on_drop`。
- [x] 补回归测试，确保 timed-out shell command 不会在 session 已 `TimedOut` 后继续写入副作用。
- [x] 补中文教程并提交。

完成标准：

- timeout 不只是返回 `ExecutionState::TimedOut`，还会切断当前 shell 子进程继续执行的路径。
- 实时外部 cancel / abort signal 仍是后续独立阶段，不能把本阶段误写成完整抢占式取消。

### Phase 15: Terminal Cancel Guard Coverage

- [x] 复查 Phase 12 的 terminal cancel guard 测试是否覆盖所有被拒绝终态。
- [x] 将 completed-only 回归测试扩成 completed / failed / timed-out 三类终态覆盖。
- [x] 保持 runtime 行为不变，只防止后续重构放松终态边界。
- [x] 补中文教程并提交。

完成标准：

- `cancel_session(...)` 的终态保护不只由 completed case 间接代表。
- failed / timed-out session 不能被事后重写为 cancelled。

### Phase 16: Continue After Timeout Re-entry Guard

- [x] 审计 `continue_session(...)` 在 timed-out snapshot 后是否仍走统一 runtime 主循环。
- [x] 补回归测试，证明 timed-out session 可以用 fresh input 继续，而不会复活旧的 timed-out tool turn。
- [x] 验证历史 `SessionTimedOut` 事件保留，新一轮 `SessionResumed` / completed snapshot 正常写入。
- [x] 补中文教程并提交。

完成标准：

- `TimedOut` 是一次执行的终态，不是整个 session 的不可重入终态。
- timeout 后继续同一 session 只能执行 fresh turn，不能继续旧 shell 副作用。

### Phase 17: Live In-flight Tool Cancellation

- [x] 对照 `claude-code-best` abort controller / tool context 主线，选择最小 API：把 cancellation 放入 `ToolContext`，不改 `ToolExecutor` trait 签名。
- [x] 增加 runtime 内部 per-session running tool cancellation registry，让 `cancel_session(...)` 能命中正在执行的 tool future。
- [x] 让 shell execute / execute_streaming 在收到 cancellation 时返回 `ToolErrorKind::Cancelled`，并保持 `kill_on_drop` 兜底。
- [x] 覆盖 pending approval 后 approve 执行中的 live cancel：已输出 stdout chunk 保留，但不会写入 completed event，也不会继续产生 shell 副作用。
- [x] 补 tools / runtime 回归测试。
- [x] 补中文教程并提交。

完成标准：

- 已知 session id 的 running tool 可以被 `cancel_session(...)` 中断，而不是只能等 timeout 或 tool 自己结束。
- 本阶段不新增 start_task 外部预分配 session id / CLI 入口；start_task 首轮 live cancel 需要后续公开运行句柄设计。

### Phase 18: Continue-Session Live Cancel Coverage

- [x] 复查 Phase 17 是否只覆盖 approve-pending 分支。
- [x] 补 runtime 回归测试，证明 `continue_session(...)` 正在执行 tool 时，`cancel_session(...)` 也能命中 live cancellation registry。
- [x] 验证 resumed turn 的 `SessionResumed` / stdout chunk 保留，但不会写入 completed event 或继续 shell 副作用。
- [x] 补中文教程并提交。

完成标准：

- live cancellation 不只在 approval-resume 分支有效，也覆盖已知 session id 的普通 resumed turn。
- `continue_session(...)` 的 running tool 被 cancel 后，session 终态仍收敛到 `Cancelled`。

### Phase 19: First-Turn Live Cancel Anchor

- [x] 在 runtime 内部增加 live session fence，让 `session_id -> task_id` 在首轮执行期间也是可见的一等运行态，而不是只能等 snapshot。
- [x] 让 `cancel_session(...)` 在无 snapshot 时也能命中 live session，并写出 cancelled snapshot。
- [x] 让 `run_session(...)` 的 cancelled return path不再回读 store，而是直接使用内存中的 live task identity，避免取消并发下的 reread race。
- [x] 补 runtime 回归测试，证明首轮 tool 已开始但尚无 snapshot 时也能被 cancel。
- [x] 补中文教程并提交。

完成标准：

- 只要 runtime 已经进入首轮 live session，`cancel_session(...)` 就不再被“必须先有 snapshot”卡死。
- 本阶段仍不公开 first-turn preallocated session id；这里只先补 runtime 内核锚点和并发一致性。

### Phase 20: Live Session Generation Fence

- [x] 给 runtime 的 live session registry 增加 generation lease，避免同一 `session_id` 上旧 run 的 stale finally 清掉新 run 的 live entry。
- [x] 让 `unregister_live_session(...)`、cancelled handle 读取、terminalizing 标记都按 generation ownership 生效，而不是只按 `session_id` 覆盖。
- [x] 补 runtime 回归测试，证明 stale generation 看不到新 run 的 cancelled handle，也不会移除新 generation。
- [x] 补中文教程并提交。

完成标准：

- runtime 的 live-session ownership 不再只是“最后一次写入覆盖”，而是具备 `claude-code-best` `QueryGuard` 式 stale-finally fence。
- 本阶段只收口内部 ownership；不顺手扩 public live handle、CLI cancel/approve/deny 或 reattach control plane。

### Phase 21: CLI Session Control Surface

- [x] 在 CLI 暴露已有 runtime 控制能力：`cancel`、`approve`、`deny`。
- [x] 保持 `resume` 仍然是只读入口，但补足 pending approval 的可操作信息：`call_id`、`tool_name`、`turn_index`、trace / step 标识。
- [x] 补 CLI 单测，覆盖 pending approval 输出和 `deny --reason` 的参数约束。
- [x] 同步 README 和中文教程。

完成标准：

- 操作者不再需要直接翻 JSONL 才能继续 pending approval 或取消 session。
- 本阶段只公开已有 runtime/session 能力，不引入 live handle、attach/reconnect 或新的 control protocol。

### Phase 22: Explicit Runtime Session Identity

- [x] 给 runtime 增加显式 session identity 入口：允许调用方先拿到 `session_id`，再用它启动首轮 task。
- [x] 保持默认 `start_task(...)` 语义不变，只把“显式 session id”做成附加 public API。
- [x] 补 runtime 回归测试，证明显式 session id 会写入真实事件流，并且首轮 live cancel 可通过 public API 触发。
- [x] 补中文教程并提交。

完成标准：

- 首轮 public session identity 不再只能依赖内部 `run_session(...)` 测试入口。
- 这一步仍然不引入 public live handle；只是把首轮 session id 变成可外部持有的一等输入。

### Phase 23: CLI Explicit Run Session Id

- [x] 给 CLI `run` 增加可选 `--session-id`，把 Phase 22 的 runtime API 暴露给操作面。
- [x] 补 CLI 单测和 README 示例，说明默认仍自动分配 session id，只有需要外部控制时才显式传入。
- [x] 补中文教程并提交。

完成标准：

- 外部调用者如果要在首轮执行期间预先掌握 session identity，不需要再改库调用代码或走内部测试 helper。
- 本阶段仍不扩 attach/reconnect/live handle；只公开显式 identity。

### Phase 24: Explicit Session Start Collision Guard

- [x] 收紧 `start_task_with_session_id(...)`：如果 `session_id` 已经 live，或者已经有持久化 session 历史，则拒绝再次 start。
- [x] 明确复用已有 session 的唯一入口仍然是 `continue_session(...)`，而不是重复 start 同一个 id。
- [x] 补 runtime 回归测试，覆盖 persisted-session collision 和 live-session collision。
- [x] 补中文教程并提交。

完成标准：

- 显式 session identity 不会因为重复 start 把两个 run 混进同一个 durable session。
- 这一步只做 runtime admission fence，不引入跨进程锁或 attach/reconnect 协议。

### Phase 25: Public Live Session Handle

- [x] 在 runtime 公开一等 `LiveSessionHandle`，让调用方在首轮 live 执行开始后立刻持有显式 `session_id` 与 live generation ownership，而不是只拿到内部 task 状态。
- [x] 在 runtime 公开 start-live 入口：启动后立即返回 `LiveSessionHandle`，并同时返回独立的 completion task / future handle，避免把“开始执行”和“等待完成”绑死成同一个阻塞调用。
- [x] 在 `LiveSessionHandle` 上公开 generation-aware interrupt / cancel 路径，保证 stale handle 只能影响自己所属的 live generation。
- [x] 补 runtime 回归测试，证明同一 `session_id` 上旧 generation 的 live handle 不会取消新 generation。
- [x] 同步 README 和中文教程，明确这是 runtime library surface，而不是 attach/reconnect 或新的 CLI live control。

完成标准：

- runtime 外部调用者现在可以 first-class 持有“谁在 live 跑、归谁控制”的公开句柄。
- live cancel / interrupt 已具备 generation ownership fence，不会出现旧 handle 误杀新 generation 的并发问题。
- 本阶段仍然不引入 attach/reconnect、跨进程 live bridge protocol 或新的 CLI live control 命令。

### Phase 26: Same-Process Live Attach Admission

- [x] 先落最小 safe slice：runtime 提供 same-process `attach_live_session(...)` lookup，只按 `session_id` 重新拿回当前 attachable 的 `LiveSessionHandle`。
- [x] attach lookup 只对当前 generation 生效；terminalizing 或 cancelled live entry 不可附着。
- [x] attached handle 继续复用已有 generation fence；旧 generation attach handle 不得中断新 generation。
- [x] 再补 typed attach admission API，显式区分 `NotLive`、`Cancelled`、`Terminalizing` 和 `Attached`，而不是把非 attachable 状态全部折叠成 `None`。
- [x] 对 waiting-for-approval persisted boundary 增加独立 typed inspection，显式区分 `Waiting(PendingToolApproval)`、`NotWaiting` 和 `Cancelled`，同时保持 waiting session 不再占有 live ownership。
- [x] 把 waiting inspection 的 `Waiting(...)` 分支进一步收口成 runtime-only `PendingToolApprovalHandle`，直接携带 `session_id`、`task_id` 和当前 pending payload，并提供薄 resolve helper。
- [x] 再补 typed resolution inspection，显式回答一个 `PendingToolApprovalHandle` 当前是否仍然可解析、已经 cancelled、已经不再 waiting，还是 call id 已 stale。
- [x] 为 pending approval 边界补独立 `request_id`：runtime 进入 waiting 时 mint，snapshot / resume / inspection handle 全链路保留并显式暴露；但这一步只增加 request identity visibility，还不把 resolver admission 切到 `request_id`。
- [x] 把 `PendingToolApprovalHandle` admission 切到 request-id-first：当前 waiting boundary 和 inspected handle 都有 `request_id` 时优先比较 `request_id`，否则回退到 `call.id` 兼容 legacy snapshot / event-only pending approval；薄 resolve helper 与 resolution inspection 共用同一 matcher。
- [x] 在不改变旧 `approve_pending_tool_call(...)` / `deny_pending_tool_call(...)` 语义的前提下，再补 request-id-native raw runtime approve / deny：新 API 直接按 `session_id + request_id` resolve 当前 waiting boundary，并对 cancelled、not waiting、stale request_id、legacy `request_id = None` 做显式分支；旧 `call.id` API 保留为兼容路径。
- [x] 同步 README 和中文教程，明确这一步仍然只是 same-process runtime attach admission visibility，不是 CLI attach/reconnect，也不是 bridge protocol。

完成标准：

- runtime 调用方在同一进程里，如果只剩 `session_id`，可以重新 lookup 当前可附着的 live handle。
- runtime 调用方还能显式看见“为什么当前不能 attach”，而不是只能得到空值。
- runtime 调用方还能显式检查 persisted approval boundary，而不用把 waiting-for-approval 误判成 retained live session。
- runtime 调用方还能直接持有 pending approval handle 并通过薄 helper 继续解析当前审批请求，不需要自行拼装 `session_id + call_id`。
- runtime 调用方还能在真正 resolve 前，typed 地确认这个 handle 当前是否仍然可解析。
- runtime 调用方还能看到稳定的 pending approval `request_id`，并确认它能跨 waiting snapshot / resume 保留下来。
- runtime 调用方还能依赖 `request_id` 作为 pending approval handle 的主 admission 键，同时保持 legacy snapshot / event-only 的 `call.id` fallback。
- runtime 调用方还能直接使用 `session_id + request_id` 的 raw approve / deny 入口，不必先拿 handle 再回退到 `call.id`；但 legacy snapshot / event-only pending approval 仍明确要求走旧 `call.id` 兼容路径。
- 这一步不引入 CLI live control、跨进程 attach/reconnect、bridge/remote reconnect 协议。

### Phase 27: Unified Runtime Session Control Boundary Inspection

- [x] 在 runtime 内补一个统一的 typed inspection，直接回答“当前哪个 control boundary 正在拥有这个 `session_id`”，不再要求调用方手动 fan out 到 live attach、pending approval 和 snapshot state。
- [x] 复用已有 runtime 语义和 handle：live 当前 generation 继续复用 `LiveSessionHandle`，waiting boundary 继续复用 `PendingToolApprovalHandle`，并保留 `request_id` 可见性。
- [x] 显式区分 attached/live、terminalizing、cancelled、waiting-for-approval、persisted `Completed` / `Failed` / `TimedOut`，以及 missing / no control boundary。
- [x] 保持这一步 strictly runtime-only and read-only：不改 live attach admission、pending approval resolve 语义，不新增 CLI、bridge protocol 或 mutator。
- [x] 补 runtime 回归测试覆盖以上状态，并补中文教程。

完成标准：

- same-process runtime 调用方只用一个只读 API，就能 typed 地知道当前 control boundary。
- persisted terminal non-live states 不再被折叠成 generic not-live。
- 这一步仍然只是 runtime library visibility 收口，不把 attach/reconnect 或跨进程 control plane 提前承诺出去。

### Phase 28: Same-Process Attach/Reconnect Admission Projection

- [x] 在已有 `SessionControlBoundaryInspection` 之上补一个更聚焦的 runtime-only typed projection，直接回答“同一进程里的新调用方现在能不能按这个 `session_id` attach/reconnect”。
- [x] 复用已有 runtime handle/boundary：attachable 继续返回 `LiveSessionHandle`；waiting-for-approval 继续返回 `PendingToolApprovalHandle`，因此 `request_id` 可见性原样保留；cancelled / terminal persisted state 继续复用既有 boundary struct。
- [x] 显式区分 attachable live generation、waiting-for-approval 阻塞、terminalizing live ownership、cancelled、persisted `Completed` / `Failed` / `TimedOut`，以及 missing / no session boundary。
- [x] 保持这一步 strictly runtime-only and read-only：不改 `attach_live_session(...)`、`interrupt_live_session(...)`、pending approval resolution、unified boundary inspection 语义，不新增 CLI reconnect、bridge protocol 或新 mutator。
- [x] 补 targeted runtime tests，锁住 waiting-for-approval 优先阻塞 reconnect，即使该 session 已经 non-live；同时确认 cancelled / terminal states 不会塌缩成 missing。
- [x] 同步 README 和中文教程，明确这一步只是 same-process runtime admission groundwork，不是 CLI reconnect 或 bridge protocol。

完成标准：

- same-process runtime 调用方如果只持有 `session_id`，可以直接拿到 typed attach/reconnect admission answer，而不必自己解释 unified boundary。
- waiting-for-approval、cancelled、terminalizing、persisted terminal states 都保持精确可见，不会被误判成 generic missing/not-live。
- 这一步仍然只是在 runtime library 内把 attach/reconnect admission 说清楚，不提前承诺新的控制面协议。

### Phase 29: Same-Process Atomic Attach/Reconnect Attempt

- [x] 在已有 `inspect_attach_reconnect_admission(...)` 之上补一个 runtime-only atomic attempt API，直接把 `session_id` 变成“attached `LiveSessionHandle` 或 typed blocked reason”，不再要求调用方先 inspect 再单独 attach。
- [x] 复用已有 runtime handle/boundary：成功分支直接返回 attached `LiveSessionHandle`；waiting-for-approval、terminalizing、cancelled、persisted `Completed` / `Failed` / `TimedOut`、missing 继续复用既有 typed result payload。
- [x] 保持这一步 strictly runtime-only：不改 `inspect_attach_reconnect_admission(...)`、`inspect_session_control_boundary(...)`、`attach_live_session(...)`、`interrupt_live_session(...)` 或 pending approval resolution 语义，不新增 CLI reconnect、bridge protocol 或跨进程 live ownership 恢复。
- [x] 补 targeted runtime tests，锁住 attach success、waiting request-id 保留、terminalizing、cancel overlap、persisted terminal distinctness、missing，以及与 `inspect_attach_reconnect_admission(...)` 的逐类 parity。
- [x] 同步 README 和中文教程，明确这一步只是 same-process runtime control-plane semantics 的进一步收口，不是 CLI reconnect，也不是 bridge protocol。

完成标准：

- same-process runtime 调用方如果已经知道 `session_id`，可以一次调用拿到 attached `LiveSessionHandle` 或精确 typed blocked reason。
- 调用方不必再手写“先 inspect admission，再把 attachable 分支转成 handle”的重复胶水代码。
- 这一步仍然只覆盖 runtime library 内的同进程控制面，不提前承诺 CLI、bridge 或远端 reconnect 语义。

### Phase 30: Same-Process Reconnect Ownership Lease

- [x] 在已有 `attach_reconnect_session(...)` 之上增加 runtime-only reconnect claimant lease；success 分支继续复用 live generation，但不把 reconnect ownership 混进 `LiveSessionHandle` 本身。
- [x] `attach_reconnect_session(...)` success 时 mint 独立 `ReconnectOwnershipClaim`；同一 live generation 上第二个 same-process attach 不再返回第二个 success，而是返回 typed ownership conflict。
- [x] 新增 runtime-only claim release API，并让 release 按 `generation + claim_id` 生效，避免 stale release 清掉较新的 claim。
- [x] 保持 ownership generation-scoped：新 live generation 不会被旧 claimant 阻塞；existing waiting-for-approval、terminalizing、cancelled、`Completed` / `Failed` / `TimedOut`、missing 仍然优先返回各自既有 typed blocked reason。
- [x] 保持 strictly runtime-only：不改 `inspect_session_control_boundary(...)`、`inspect_attach_reconnect_admission(...)`、`attach_live_session(...)`、`interrupt_live_session(...)`、pending approval resolution、CLI reconnect、bridge protocol。
- [x] 补 targeted runtime tests，覆盖首个 attach claim、ownership conflict、release 后重 attach、stale release、不阻塞新 generation，以及 blocked reasons 优先级。
- [x] 同步 README 和中文教程，明确这一步只是 same-process runtime ownership/conflict semantics，不是 CLI reconnect，也不是 bridge/protocol 工作。

完成标准：

- same-process runtime 调用方在 attach/reconnect success 后，会拿到独立的 reconnect claimant lease，而不是隐式共享 live execution handle。
- 同一 live generation 的 reconnect ownership 冲突现在是显式 typed runtime 结果，不再默默给出第二个 success。
- 这一步仍然只收口 runtime library 内部 ownership/conflict 语义，不把 CLI、bridge、跨进程 reconnect 提前定死。

### Phase 31: Reconnect-Claim-Aware Runtime Interrupt

- [x] 在 runtime 内补一个只接受 `AttachedReconnectHandle` 的 claim-aware interrupt mutator，不再让 reconnect owner 只能退回到裸 `LiveSessionHandle`。
- [x] mutator 先按 `generation + claim_id` 确认当前调用方仍然拥有这条 reconnect claim；released、同 generation 的更新 claim_id、旧 generation claim 都显式返回 stale / not-owner 错误。
- [x] ownership 校验成功后继续复用已有 generation-aware interrupt / cancel 路径，不另写第二套取消实现。
- [x] 保持 waiting-for-approval、terminalizing、cancelled、persisted terminal、missing 等既有 runtime control boundary 优先级；claim ownership 不能覆盖这些边界。
- [x] 补 targeted runtime tests，覆盖当前 owner 可中断、released claim、同 generation 旧 claim_id、旧 generation、ownership conflict loser，以及 blocked state guard。
- [x] 同步 README 和中文教程，明确这一步仍然只是 same-process runtime-only control mutation，不是 CLI reconnect，也不是 bridge/protocol 工作。

完成标准：

- attach/reconnect 成功后拿到的 runtime-only ownership handle 现在既能 release，也能在 ownership 仍有效时做 claim-aware interrupt。
- reconnect mutator 不再允许裸 live handle 绕过 reconnect ownership fence。
- 这一步仍然只覆盖同进程 runtime control mutation，不提前承诺 CLI reconnect、bridge protocol 或跨进程 ownership 恢复。

后续说明：

- Phase 29-32 这条 same-process reconnect 线已经在 Phase 35 的统一 control family 中收口完成。
- attach / reconnect 的跨进程 / 远端 control plane，不再作为本组局部 follow-up，改由后文 Phase 37 统一处理。

### Phase 32: Claim-Aware Reconnect Admission Inspection

- [x] 在 runtime 内补一个新的 claim-aware attach/reconnect inspection，不改现有 `inspect_attach_reconnect_admission(...)` 的既有 boundary 语义。
- [x] 该 inspection 在 live generation 无 claim 时继续返回 `Attachable`；若当前 generation 已有 reconnect owner，则返回 typed `OwnershipConflict`，但不暴露内部 `claim_id`。
- [x] waiting-for-approval、terminalizing、cancelled、`Completed` / `Failed` / `TimedOut`、missing 等 boundary 仍然优先于 ownership visibility，旧 generation 的 stale claim 也不能阻塞新 generation。
- [x] 补 targeted runtime tests，覆盖 attachable、ownership conflict、released claim、old-generation stale claim，以及 blocked states 和与 `attach_reconnect_session(...)` 的 parity。
- [x] 同步 README 和中文教程，明确这一步仍然只是 same-process runtime-only visibility，不是 CLI / bridge / protocol 工作。

完成标准：

- runtime 调用方现在可以在不触发 attach mutation 的前提下，提前看见“当前可 attach”与“当前会撞 ownership conflict”的区别。
- 该 inspection 仍然复用既有 runtime boundary 优先级，不把 blocked states 压扁成 ownership conflict。
- 这一步只补 visibility，不新增 claim transfer、takeover、CLI reconnect 或跨进程语义。

## Gap-Driven 并行执行重排

基于 `claude-code-best-gap-list.md` 和 `claude-code-best-reaudit-plan.md`，当前主线已经不再是继续深挖 same-process reconnect 小 patch，而是进入三条更大的缺口：

1. 命令系统抽象仍停在 process-level CLI subcommands。
2. control plane 仍停在 same-process runtime surface，没有独立 request lifecycle。
3. richer orchestration 仍缺统一 stop/control hook 插入点。

后续执行按三包拆分，而不是单线程继续补 runtime 边角：

- `Package A`: Command Abstraction Foundation
- `Package B`: Control Request Foundation
- `Package C`: Stop / Orchestration Hook Foundation

并发规则：

- `Package A` 拥有 command contract、registry、CLI routing adapter；不碰 remote/control request 持久化。
- `Package B` 拥有 control request typed contract、runtime/session persistence、request inspection；不碰 command registry。
- `Package C` 拥有 runtime orchestration hook insertion 和 tool/query stop lifecycle；不新增 transport/CLI 命令。
- `Package A` 与 `Package B` 可以并发。
- `Package C` 只在 `Package A` 的 command runtime insertion point 和 `Package B` 的 control request skeleton 稳定后开始主实现。
- `protocol/schema`、query aggregate、CLI 表层帮助文本只做被动配套，不单独起线。

### Phase 33: Command Abstraction Foundation

- [x] 在 `core` 定义最小 command contract：命令种类、调用上下文、执行结果、availability / immediate / user-invocable 这类一等元数据。本轮先只覆盖一个 built-in `cancel-session` 命令的 typed input/output/result。
- [x] 保持现有 clap subcommands 可用；本阶段不追 slash/UI 兼容，只增加 runtime-first command 中间层。CLI `cancel` 仍保持原 flags / 参数形式，只把内部实现改成走 runtime command dispatch。
- [x] 在 `runtime` 引入最小 command registry / dispatch surface，让命令不再只能作为进程级子命令存在。本轮 registry 只注册一个 built-in cancel command，不扩 plugin/remote 入口。
- [x] 先落一个 built-in runtime command 竖切片，证明 command contract 能进入运行时而不是停在 schema/doc。`cancel_session(...)` 现在被 wrapped 成第一条 built-in runtime command。
- [x] 补 `core` / `runtime` targeted tests。本轮同时补了 CLI 侧薄 adapter 测试，锁住 cancel 子命令到 runtime command 的路由。
- [x] 同步 README、本文 checklist 和中文教程。

完成标准：

- `xagents` 具备“command as runtime node”的第一层抽象，而不是只有 clap subcommand。
- 现有 CLI 仍然能跑；没有为了引入 command abstraction 强行重写入口。
- 本阶段不做 remote command filtering、skills/plugin loader、UI 命令选择器。

建议验证：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo fmt --check
```

### Phase 34: Control Request Foundation

- [x] 第一执行切片：在 `core` 定义最小 control request contract，只先落 `ControlRequestId`、`ControlRequestKind`、`ControlRequestState`、`ControlRequestResolutionSummary`、`ControlRequestTarget`、`ControlRequestRecord`，保持 transport-neutral。
- [x] 第一执行切片：把当前 pending approval 映射成第一版 `ControlRequestRecord`；优先复用 `PendingToolApproval.request_id`，legacy / event-only pending approval 在缺失 `request_id` 时回退到稳定的兼容 request id。
- [x] 第一执行切片：在 `runtime` / `session` 增加最小统一 inspection，至少能看见 active pending approval，以及 cancelled session 的 resolved control-request-shaped summary。
- [x] 第一执行切片：补 `core` / `runtime` / `session` targeted tests，并同步 README / 本文 checklist / 中文教程。
- [x] 第二执行切片：把 resolved pending approval 也投影成统一 `ControlRequestRecord` summary，当前覆盖 `Approved`、`Denied { reason }` 和 pending approval / session cancel overlap 的 `Cancelled { reason }`。
- [x] 第三执行切片：保持现有 `approve_pending_tool_call*` / `deny_pending_tool_call*` public API 不变，但在 `runtime` 内把 approve / deny 的 pending approval resolution path 收口到共享 workflow，统一 boundary extraction、`request_id`/`call_id` 匹配和 resolution bookkeeping。
- [x] 第五执行切片：保持现有 `cancel_session(...)` / `interrupt_live_session(...)` / `interrupt_attached_reconnect_session(...)` public API 不变，但在 `runtime` 内把 session cancel resolution path 收口到共享 workflow，统一 prepare / run / finalize bookkeeping，并保持 stale live handle / stale reconnect claim 先失败、且不会污染当前 control-request observation。
- [x] Review fix：补并发 cancel resolution 回归覆盖，锁住同一 session 上双 `cancel_session(...)` 与 `cancel_session(...)` / `interrupt_live_session(...)` 竞态只会收敛为一条 cancel resolution，不会重复写 `SessionCancelled` / `SessionSnapshotted`，也不会投影出自相矛盾的 control request。
- [x] Review fix follow-up：让 per-session cancel lock registry 在成功和报错路径结束后都能自清理，避免伪造 `session_id` 无限堆积；同时把并发 cancel 测试 hook 改成按 `session_id` 隔离，避免并行测试互相覆盖。
- [x] Phase 34 的 runtime-only foundation 已经收口完成；更高层 stop / interrupt orchestration 继续推进时，改由后文 Phase 36 / Phase 38 承接，而不再把开放 TODO 留在本 phase 内。
- [x] 第四执行切片：扩展 control request inspection，新增 runtime-only matrix projection，把当前 `ControlRequestRecord` 与 stale-handle / ownership conflict / boundary rejection 放进同一 typed family；保持既有 inspect / attach / resolve public API 语义不变。
- [x] Review fix：matrix inspection 改为基于单次共享 observation 投影 request 与 boundary / handle state，避免跨多次 await 拼出自相矛盾的组合；并补回归测试覆盖“先观察、后 cancel / claim”的旧竞态窗口。
- [x] 现有 same-process API 继续保持可用；websocket / bridge / remote transport 改由后文 Phase 37 单独开题。

完成标准：

- `xagents` 拥有独立于具体 transport 的 control request typed lifecycle。
- pending approval `request_id` 不再只是局部 admission 键，而是进入统一 control request 基础设施。
- 本阶段不做 remote session manager、不做 CLI protocol、不做 viewer/controller 分离。

建议验证：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
```

### Phase 35: Stop / Orchestration Hook Foundation

- [x] 第一刀先在 `runtime` 内补一个最小可用的 `post_turn` hook seam：no-op 实现、builder 注入、runtime-local context、`Continue` / `StopAfterTurn` 决策。
- [x] 让 command dispatch、control request、tool orchestration 都能挂在同一组 runtime turn boundary 上，而不是各自走 helper。本轮先落一条窄竖切片：completed worker tool turn 可以经 `post_turn` hook 复用现有 runtime command machinery 派发当前 session 的 built-in `cancel-session`，随后 `inspect_control_request(...)` 可见 resolved session-cancel boundary，且不会继续消费已排队的 follow-up。
- [x] 至少补一个可测试的 post-turn / stop hook 竖切片，证明 richer orchestration 有统一落点。
- [x] 第一刀保持 runtime-only 和窄边界：no-op hook 下 planner/tool/session 语义不变，不引入通用 automation framework。
- [x] 补 runtime targeted tests：覆盖 no-op、worker tool turn stop、hook context。
- [x] review fix：hook `Err` 不再绕过 finalize/live cleanup，且 `TurnCompleted.continue_to_next` 记录的是 hook 决定后的有效 continuation。
- [x] review fix follow-up：post-turn 派发 `cancel-session` 时，cancelled snapshot 继承刚完成 turn 的 in-memory bookkeeping，保留 fresh `turns_completed` / `last_compaction_seq`，并补回归测试直接锁住这两个字段。
- [x] 在现有 `post_turn -> RuntimeCommand` 竖切片上补最小 runtime-only per-session command queue：当前 session 的 built-in `cancel-session` 先入队，再在共享 turn boundary drain，并确保发生在任何 queued follow-up turn 被消费之前；未使用队列时保持 no-op。
- [x] review fix：post-turn command queue 改为按 live generation 隔离 ownership；旧 generation 的 queued command 不会泄漏到新 generation，也不会被错误 generation 的 cleanup 一起清掉。
- [x] 在现有 generation-scoped post-turn command queue 上补一个 runtime-only deferred live cancel API：第二个 same-process runtime caller 可以拿 `LiveSessionHandle` 为当前 generation 排队 built-in `cancel-session`，并在下一 shared turn boundary 复用同一 queue + drain path 做 graceful cancel；stale handle 不得给新 generation 排队。
- [x] review fix：deferred live cancel 的 admission 和 queue insertion 在同一个 live-session critical section 内完成；如果当前 generation 在 admission 途中失效，不得留下 orphaned queued command，也不能返回假成功。同时，若 queued cancel 会先于 follow-up turn drain，持久化的 `TurnCompleted.continue_to_next` 必须反映这个有效结果。
- [x] review fix follow-up：shared turn boundary 先抽取当前 generation 的 deferred command batch，再持久化 `TurnCompleted`；这样晚到但仍赶在 boundary capture 前入队的 deferred cancel 仍会阻止 follow-up，而 capture 之后的新命令则留给下一次 boundary，并补 race 回归测试直接锁住这个窗口。
- [x] review fix follow-up：same-generation deferred live cancel 改成显式幂等。runtime 现在为每个 live generation 记录一个 pending deferred cancel 标记；只要该 generation 已经有待处理 cancel，后续 `cancel_after_current_turn(...)` 就在 admission path 直接 coalesce 成成功 no-op，不再在 boundary 前重复入队，也不会在 boundary capture / drain 窗口里因为 live state 已标记 cancelled 而返回假错误。旧 generation 标记继续按 generation 隔离，不会阻塞新 generation。
- [x] 在不改变 queue ownership 的前提下，为 `AttachedReconnectHandle` 增加 claim-aware deferred cancel API：enqueue 前先验证当前 reconnect ownership，再复用现有 generation-scoped deferred cancel queue 和 built-in `cancel-session` drain path。released / stale / same-generation reclaimed claim 必须在 admission 时失败且不留下 orphaned queue；attached-handle defer 与裸 `LiveSessionHandle` defer 继续按 generation 维度 coalesce。
- [x] 为 `AttachedReconnectHandle` 增加 typed inspection API，让 same-process caller 在 mutation 前就能区分 `CurrentOwner / Released / Reclaimed / StaleLiveGeneration`，以及当前 session 已经落到 `Terminalizing / Cancelled / Completed / Failed / TimedOut / Missing` 哪个 boundary，而不是只能从 mutator error string 反推状态。实现继续只复用现有 live registry、reconnect ownership registry 和 session-control boundary 观察，不扩 queue / bridge 语义。
- [x] 在 typed inspection 之上补两个 attached-reconnect attempt API：interrupt attempt 和 deferred-cancel attempt。它们先走 `inspect_attached_reconnect_handle(...)`，只有 `CurrentOwner` 才继续进入现有 mutator workflow；其他状态一律返回 typed blocked result，而不是把 released / reclaimed / stale / terminalizing / cancelled 等路径压回 error string。现有 immediate APIs 保持不变。
- [x] 为 `AttachedReconnectHandle` 增加 matrix API，把当前 control-request 投影和当前 attached-handle boundary 合并到一次 observation 里返回，避免调用方自己 fan-out `inspect_control_request(...)` + `inspect_attached_reconnect_handle(...)` 并在多次 await 之间吃到状态撕裂。实现继续复用 `observe_session_control(...)`、matrix observation test hook 和单次 observation discipline，不扩 queue / claim / bridge 语义。
- [x] 为 `AttachedReconnectHandle` 增加 typed release attempt API，避免调用方继续直接用 `release_attach_reconnect_claim(&ReconnectOwnershipClaim) -> bool` 再自己补 reinspection。新 API 先走现有 attached-handle inspection，`CurrentOwner` 时映射成 typed success，其他 released / reclaimed / stale / terminalizing / cancelled 等状态统一返回 typed blocked result；raw release API 保持不变。
- [x] review fix：`attempt_release_attached_reconnect_handle(...)` 不再把 inspection 之后的 raw release 失败误报成 `Released`。如果 ownership 在 race window 内被释放或被同 generation 新 claim 抢走，attempt API 会重新 inspection 并返回现有 typed blocked state；同时补 targeted regression test 直接锁住这条窗口。
- [x] 在不改变 interrupt / deferred-cancel / release 既有语义的前提下，为 `AttachedReconnectHandle` 增加统一 action entrypoint：调用方现在可以通过一个 runtime-only attempt API 分派三种 action，而旧的三个 attempt 方法退成薄 wrapper。实现继续复用同一条 typed inspection 和既有 mutator workflow，不改 queue、claim storage 或 transport surface。
- [x] 在统一 action 语义之上，为 `AttachedReconnectHandle` 增加 single-observation action availability inspection：调用方现在可以一次性看见 `Interrupt / DeferredCancel / Release` 三个 action 当前是 `Available` 还是被哪种 typed boundary 阻塞，而不必 fan-out 到三个 attempt API。实现继续复用 `observe_session_control(...)`、attached-handle matrix discipline 和既有 typed boundary，不改实际 action、queue、claim storage 或 transport surface。
- [x] review hardening：unified attached-reconnect action attempt 不再只对 release 做 post-inspection race 收口。现在 interrupt / deferred-cancel 在 inspection 看到 `CurrentOwner` 之后，如果 direct mutator 因 claim/live state 变化失败，也会立即 re-inspect 并在已变成 blocked boundary 时返回现有 typed `Blocked(...)`，而不是把 stringly mutator error 暴露给调用方；只有 reinspection 仍是 `CurrentOwner` 时才保留原始错误。
- [x] 开始把这条 runtime-only attached-reconnect control 面重新接回更高一级的 session control surface：新增基于单次 `observe_session_control(...)` 的 session-level action availability inspection。调用方现在只给 `SessionId`，就能同时看到当前 control-request 投影、当前 session control boundary，以及 session scope 的基础 same-process action availability，当前最小覆盖 `cancel-session` 和 `attach-reconnect`。实现保持只读，不执行动作，不扩 bridge/transport 语义。
- [x] 在 session-level same-process action availability 之上，新增统一的 session action attempt surface，当前只覆盖已经存在于 session scope 的 `CancelSession` 和 `AttachReconnect`。调用方现在可以直接用 `SessionId` 发起一个 typed action attempt，并拿到 typed success / blocked 结果；现有 `cancel_session(...)` 和 `attach_reconnect_session(...)` 保持不变，继续作为底层行为入口。
- [x] 沿同样思路，把更高层 control-request 线重新接回 `PendingToolApprovalHandle`：新增 unified pending-tool-approval action availability inspection。调用方现在可以对一个 pending handle 一次性看到当前 request/current-handle state，以及 `Approve / Deny` 两个 control-request action 当前是否可用，而不必 fan-out 到多个 inspection。实现继续复用 `inspect_pending_tool_approval_handle_matrix(...)` 的单次 observation discipline，不改 approve/deny API 本身。
- [x] 在 pending-tool-approval action availability 之上，新增统一的 typed action attempt surface，当前覆盖 `Approve` 和 `Deny`。调用方现在可以直接对 `PendingToolApprovalHandle` 发起一个 runtime-only action attempt，并拿到 typed success / blocked 结果，而不必手动拼 availability inspection + `approve_pending_tool_approval_handle(...)` / `deny_pending_tool_approval_handle(...)`。实现继续复用同一条 single-observation availability 语义和既有 approve/deny 执行路径，direct API 保持不变。
- [x] 开始统一更高层 same-process control-request 语言：在不替换现有 session / pending 两条 typed attempt API 的前提下，新增一个 top-level enum-based family wrapper，让调用方可以通过同一个 runtime-only 入口分派 `SessionControlAction` 或 `PendingToolApprovalAction`，并拿到保留原有 typed result 的顶层结果。当前只做薄分派层，不改底层 blocked semantics、transport surface 或 protocol。
- [x] 在 top-level same-process control action family 之上，补统一的 availability/inspection wrapper。调用方现在可以直接对一个 `SameProcessControlActionTarget` 做 inspection，并拿到顶层 typed availability 结果，而不需要先判断是 session scope 还是 pending-tool-approval scope 再分支调用底层 inspection。实现继续复用现有 session / pending availability surface，本轮不改底层 inspection shape，也不碰 transport 语义。
- [x] 继续扩展同一条 top-level same-process control action family，把已经成熟的 attached reconnect branch 并进来：`SameProcessControlActionTarget` 现在也能承载 `AttachedReconnectHandle + AttachedReconnectAction`，并通过同一组顶层 availability / attempt result wrapper 暴露 interrupt / deferred-cancel / release 三类动作。实现继续只做薄分派层，复用现有 attached inspection / attempt surface，不改底层语义或 claim/queue 行为。
- [x] 为 top-level same-process control action family 补齐 attached reconnect 的 availability parity 测试，确保统一顶层 inspection 不会只覆盖 session / pending 两支。现在 `SameProcessControlActionTarget::AttachedReconnect` 的 `Interrupt / DeferredCancel / Release` 三类 availability 会逐项对齐底层 `inspect_attached_reconnect_action_availability(...)`，并覆盖被 reclaim 阻塞时的 parity。
- [x] 同步本文 checklist 和中文教程；README 留待后续更完整的 orchestration 面收口时统一更新。

完成标准：

- `xagents` 有了可以承接 richer orchestration 的统一 runtime hook 边界。
- 后续 stop hooks、post-turn automation、command queue 都有稳定插入点；本轮已经先把 per-session queue 的第一条真实行为落在 built-in `cancel-session` 上。
- 本阶段不做完整 TUI/REPL，不做自动后台工作全量复刻。

建议验证：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```

## 重新对齐后的下一阶段

Phase 33-35 已经把三条基础层补齐：

- command runtime 有了第一条真实竖切片；
- control request 有了 transport-neutral typed lifecycle；
- stop / orchestration 有了统一 runtime hook 和 per-session queue；
- same-process control family 也已经统一包住 `session`、`pending approval`、`attached reconnect` 三支。

下一阶段不再继续按“哪个 helper 还没统一”来选题，而是直接围绕 `claude-code-best-gap-list.md` 的三条大缺口推进：

1. command system 仍然缺真正的 runtime-level command family 与 consumer。
2. control plane 仍然缺跨进程 / 远端 transport contract 与 session-manager 语义。
3. richer orchestration 仍然缺 stop lifecycle、tool batch concurrency 和更高层 command consumer。

并行规则重排为：

- `Package D`: Runtime Command Family Expansion
- `Package E`: Transport / Remote Control Plane
- `Package F`: Richer Stop + Tool Orchestration
- `Package G`: Thin Adapters Only After D/E/F

执行约束：

- `Package D` 可以先做，并且应优先复用已经落地的 same-process control family，避免再造第二套 command semantics。
- `Package E` 先做 contract / lifecycle / manager semantics，再决定 CLI 或 bridge 的表层命令。
- `Package F` 可以并发做 stop lifecycle / tool orchestration audit 与最小实现，但不要绕开 `post_turn` / command queue / control request 这条已落地边界。
- `Package G` 只在 `Package D/E/F` 的语义稳定后开始；CLI / README / protocol 都是被动配套层，不再反过来驱动主线设计。

### Phase 36: Runtime Command Family Expansion

- [x] 把当前只覆盖 `cancel-session` 的 runtime command abstraction 扩成真正的 command family，优先接入已经成熟的 same-process control action family，而不是继续新增独立 helper。本轮先新增 pending approval `approve/deny` 两条 runtime commands。
- [x] 至少为一条 pending approval action 和一条 attached/session control action 落 command-runtime 竖切片，证明 `approve/deny/attach/cancel/release` 这类动作可以作为 runtime command consumer，而不是只停在 direct API。当前 pending half 由 `approve/deny pending tool approval` 完成，session half 继续由既有 `cancel-session` slice 覆盖。
- [x] 为 command family 增加统一 availability / dispatch admission，避免 CLI 或后续 TUI/bridge 自己手拼“先 inspect、再 attempt”的胶水。本轮新增 command-level availability inspection 和 typed blocked dispatch error，并继续复用 same-process control inspection/admission 语义。
- [x] 把 pending approval command input 从嵌入式 pending payload 收紧为 selector-based contract：`session_id + { request_id?, call_id }`。runtime command dispatch 现在直接走 request-id-first / call-id-fallback 的现有 resolution path，不再把整块 `PendingToolApproval` 序列化进 command target。
- [x] 把 attached reconnect 的 `release` 动作接进 runtime command family，但不外泄本地 `AttachedReconnectHandle`。当前 command contract 通过 opaque lease token 承载 owner identity，runtime 继续复用既有 attached reconnect availability / attempt 语义。
- [x] 把 attached reconnect 的 `interrupt` 动作也接进同一条 lease-token command path，证明 session-control command family 不只覆盖 release-only 的 owner lifecycle。当前 command dispatch 继续复用 lease-based attached reconnect inspection / attempt 语义，并返回统一的 `CancelSessionCommandOutput`。
- [x] 把 attached reconnect 的 `deferred-cancel` 动作也接进同一条 lease-token command path，证明 runtime command family 已经能覆盖 attached owner 的即时终结与边界延后终结两类 session-control 动作。当前 command dispatch 继续复用 lease-based attached reconnect deferred-cancel inspection / attempt 语义，并返回 lease echo output。
- [x] 保持现有 direct runtime API 和现有 clap subcommands 可用；本阶段不追 slash command 数量，也不做 plugin/skills loader。本轮没有改 CLI，也没有改 direct approve/deny/cancel APIs。
- [x] 补 `core` / `runtime` targeted tests、更新本文 checklist，并补中文教程。后续 hardening 已补 `deny` dispatch success 和 `cancel-session` command availability parity，避免 command-family 覆盖只停在 `approve` 分支。

完成标准：

- runtime command 不再只有一条 `cancel-session` 竖切片，而是能承接一组真实 control actions，包括 pending approval 与 attached reconnect owner lifecycle。
- command dispatch 开始成为 higher-level runtime entry，而不是单纯 process CLI adapter。
- 本阶段不引入 remote command filtering、不引入交互式 launcher、不引入动态 plugin command surface。

建议验证：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo fmt --check
```

### Phase 37: Transport / Remote Control Plane Foundation

- [x] 第一执行切片：先不给 CLI/bridge 暴露 live handle，而是为 attached reconnect 引入 transport-neutral 的 opaque lease token。runtime 现在可以从当前 owner handle 投影出 lease token，并按 lease token 继续做 inspection / action attempt；Phase 36 已经先用它承接 `release` / `interrupt` command slice，为后续 manager-side forwarding 留出稳定边界。
- [x] 先把 current same-process control family 与 `ControlRequestRecord` 重新抽象成 transport-neutral control-plane contract：request envelope、response envelope、controller/viewer role、reconnect intent、cancel/approval resolution lineage。当前设计稿已独立落到 `notes/claude-code-best-remote-control-plane-foundation.md`，并明确 session target、pending selector target、reconnect lease target 三类 transport-neutral target。
- [x] 先把 transport-neutral control-plane contract 的最小 message shapes 落到 `crates/core`，但不提前把 manager/runtime 执行语义一起冻结。本轮新增 remote control request/response/cancel envelope、actor role 与 transport-neutral target 类型，只做可序列化 contract，不接 websocket/CLI。
- [x] 明确哪些语义属于 runtime-internal handle，哪些可以安全升格为 transport contract；禁止直接把 `LiveSessionHandle`、`AttachedReconnectHandle` 这类本地句柄外泄成协议承诺。当前 manager-side admission skeleton 只接受 session target、pending selector target、reconnect lease target 三类 transport-safe 输入，runtime internal handle 只在内部 inspection 投影成 boundary summary。
- [x] 为 remote session manager 定义最小职责边界：session lookup、controller attach、viewer attach、ownership conflict、request forwarding、disconnect/reconnect 恢复。当前设计稿已经把 manager 职责限制在 admission + forwarding shell，不让它长成第二套执行语义。
- [x] 先落 contract / lifecycle / manager-side tests；在 transport 没稳定前，不新增 CLI live-control 命令，也不扩 protocol/schema-only 表层。当前已补 `core` envelope round-trip tests，以及 `runtime` manager-side admission skeleton tests，覆盖 controller cancel、viewer reject、pending approve、attached reconnect interrupt 四类 admission path；并继续把 manager-side request lifecycle foundation 提升成 `RemoteControlRequestRecord`，让 request/response/cancel 三件套第一次拥有稳定 record 语言。
- [x] 补设计说明、更新本文 checklist，并补中文教程。当前 Phase 37 已有独立 foundation 设计文档、admission skeleton 教程和 request-record/lifecycle 教程；后续如果继续推进，应直接转向 manager registry / forwarding execution，而不是回头扩 CLI 表层。
- [x] 先补 manager-side request registry foundation，而不是直接跳到 websocket/bridge forwarding。当前 runtime 已经有 `register_remote_control_request(...)`、`inspect_registered_remote_control_request(...)`、`apply_remote_control_cancel(...)` 三个最小入口，manager 终于可以持有 remote request lifecycle record，并把 disconnect/cancel 语义投影回同一条 record 线上。
- [x] 在不引入 websocket/CLI 的前提下，先补 remote request forwarding execution skeleton，并继续把 controller attach 这条路径从 admitted-only 推到 completed forwarding。当前 `forward_remote_control_request(...)` 会先登记 request record，再复用 runtime command / same-process kernel 执行 `cancel session`、`approve/deny pending approval`、`attached reconnect release/interrupt/deferred-cancel`；同时 `attach controller` / `reconnect controller` 已经开始返回 transport-safe `attach_payload(actor_role + lease token)`，并把该 payload 落进 `RemoteControlRequestRecord`。`attach viewer` 仍然刻意保持 admitted-only，不提前冻结远端 viewer attach payload。
- [x] 在 request-id registry 之上，补一个 session-scoped manager observation，而不是让后续 transport 层自己拼 request record。当前 `RemoteControlSessionSnapshot` 已经把 `session_id + boundary + control_request + requests` 收成一条 transport-neutral 观察面；runtime 的 `inspect_remote_control_session_snapshot(...)` 会按 session 聚合当前 remote request lifecycle，并保持 deterministic request ordering，供后续 manager / transport 直接消费。

完成标准：

- `xagents` 有一份独立于 websocket/CLI 的 remote control-plane contract 草案和最小 manager 语义。
- same-process handle 与 remote transport 之间的边界被明确写死，不再混用。
- manager-side request lifecycle 已经不再依赖裸 `request + response` 临时拼装，而是有稳定 request record 语言和最小 registry。
- 已有一条最小 forwarding execution skeleton，证明 manager 可以把 selected remote request 转发回现有 runtime kernel，而不是只停在 admission explain。
- 本阶段默认不做完整 websocket server/client 实现，不做 viewer UI，不做 bridge shell。

建议验证：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
```

### Phase 38: Richer Stop Lifecycle And Tool Orchestration

- [x] 在现有 `post_turn` hook、generation-scoped queue 和 control request foundation 之上，补更明确的 stop lifecycle：哪些 stop 是 command-driven、哪些是 policy-driven、哪些是 tool/recovery-driven。当前先落最小 typed foundation：`ExecutionEvent::TurnCompleted.stop_driver` 会按最终 resolved outcome 记录 `Command` / `Policy` / `Failure`，`Recovery` 先保留为后续 richer recovery-driven stop 的 reserved variant，暂未发射。
- [x] 审计并补最小 tool orchestration concurrency layer，至少明确单 turn 内多 tool call / tool batch 的调度、stdout/event ordering、cancel lineage 和 replay 语义。当前已先落一条 runtime-only serial tool-batch foundation：worker private prompt `__runtime_serial_tool_batch__` 可以在一个 worker turn 内按严格顺序串行执行多个 tool call，继续复用既有 `ToolCallRequested` / `Approved` / `Started` / `StdoutChunk` / `Completed|Failed` 事件，不发明新的 CLI/protocol surface，也不做并行执行；batch 在首个 failure/cancel 处中止，replay 会保留前面已完成 call 的边界。安全边界同样明确：这条 foundation 只支持 auto-approved item，非 auto-approved batch item 会在执行前整体拒绝，不支持 mid-batch pending approval。此前补过的 cancelled tool lineage 仍保持成立：in-flight tool 被 session cancel 打断时会保留显式 `ToolCallFailed { kind = Cancelled }`，避免 replay 只看见 `SessionCancelled` 而丢掉 tool boundary。
- [x] 让 richer stop / tool orchestration 继续复用现有 runtime hook insertion point，而不是再长出第二套 helper-only orchestration path。本轮 `TurnCompleted` 持久化被收回 `resolve_recorded_post_turn_outcome(...)`，继续沿现有 `post_turn` / boundary-command drain 路径推导 stop driver，没有新长 helper-only side path。
- [x] 至少补一个“command/runtime hook/control request/tool orchestration”同时贯通的竖切片，证明 richer orchestration 已经开始吃到前面三条基础层。当前已用 deferred-cancel family 补齐最小竖切片：`cancel_after_current_turn` 会在 live in-flight tool 上留下显式 cancelled tool lineage；attached reconnect / runtime-command deferred cancel 则明确停在 boundary-command `TurnCompleted(stop_driver = Command)` + `SessionCancelled` 语义，不伪造取消中的 tool failure。
- [x] 补 runtime / session / tools targeted tests、更新本文 checklist，并补中文教程。本轮 focused tests 覆盖 `None` / `Policy` / `Command` / `Failure` 四类已发射 stop cause，以及 post-turn dispatched-command failure 不会误记成 `Command`。

完成标准：

- richer orchestration 不再只是 `post_turn` seam 本身，而是出现第一条真实 consumer 主链。
- tool orchestration 的并发/顺序/cancel 边界有明确 typed 语义，而不是继续停在串行 happy path。
- 本阶段不做完整后台自动化框架，不做 UI app state，不做 analytics/ops 外围能力。

建议验证：

```bash
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test -p xagents-tools --lib
cargo fmt --check
```

### Phase 39: Thin Adapters After Mainline Semantics Stabilize

- [x] 只有在 Phase 36-38 稳定后，才开始把 CLI / README / protocol/bridge adapter 对齐到新的 command family 和 control-plane contract。当前 `schema` bundle 也开始对齐这条主线：在原有 execution/planner/session/tool 顶层 schema 之外，补齐 remote control request/response/cancel envelope、request record、session snapshot 的 top-level contract 暴露，避免 Phase 37 已稳定的 transport-neutral control-plane 只停在 Rust type 和 CLI 局部读面。
- [x] CLI 继续保持 thin adapter：优先消费 runtime command family 和 transport-neutral control contract，不直接持有局部 helper 语义。当前本地控制面仍然走 runtime command family：pending approval 的 `approve/deny` adapter 固定到 selector-based runtime command，并把 `request_id` 暴露为可选 CLI 参数；远端控制面则新增 `remote-forward <request.json>`，直接读取 `RemoteControlRequestEnvelope` 并输出 `RemoteControlResponseEnvelope`，不在 CLI 里拆 actor role / target / payload 语义。
- [x] 如果要新增 live-control / remote-control 命令，先指向已经落地的 Phase 37 contract，而不是把临时 runtime API 暴露给用户。当前已补三条 remote thin adapter：`remote-snapshot` 直接消费 `inspect_remote_control_session_snapshot(...)` 的 transport-neutral session view，`remote-request` 直接消费 request registry 里的 `RemoteControlRequestRecord`，`remote-forward` 直接消费 `forward_remote_control_request(...)` 的 request/response envelope；三者都不暴露 runtime-only handle。
- [x] 补 CLI targeted tests、文档更新和中文教程。当前 focused gate 固定为 `cargo test -p xagents-protocol --lib`、`cargo test -p xagents-cli --bin xagents-cli`、`cargo fmt --check`、`git diff --check`。

完成标准：

- 表层适配不再反向驱动主线设计。
- CLI / docs / protocol 只暴露已经稳定的 runtime semantics。

建议验证：

```bash
cargo test -p xagents-cli --bin xagents-cli
cargo fmt --check
```

### Phase 40: Durable Remote Manager State Before Transport Work

- [x] 先把 remote manager state 收回到现有 session snapshot 路径，而不是提前引入 websocket/bridge 专用 store。当前 `SessionSnapshot` 的 serde 负载已经能携带 `remote_control_requests`，并保持旧 snapshot 反序列化兼容。
- [x] 让 runtime 每次写 session snapshot 时都把当下已知的 session-scoped remote request record 一起写进去，避免 request registry 只活在单进程内。当前 waiting-for-approval / completed / cancelled 三条 snapshot 写入路径都已经复用同一条 request 注入 helper；forwarding 在把 request record 从 admitted 升级到 completed/blocked 后，也会回写最新 snapshot，避免 snapshot 停在 admitted 旧状态。
- [x] 让 session-scoped manager inspection 先具备 standalone-safe fallback：当进程内 request registry 对某个 session 为空时，`inspect_remote_control_session_snapshot(...)` 会回退到 latest snapshot 里的 persisted request records，但同进程 live registry 仍然优先。
- [x] 让 request-id inspection 至少具备 resumed-snapshot fallback：`inspect_registered_remote_control_request(...)` 仍然先查 live registry；若未命中，则会查本进程已经从 snapshot/resume 恢复出来的 request record cache，为 standalone process 读面提供最小可用的历史查找。
- [x] 补 focused tests，锁住 snapshot round-trip、fresh-runtime snapshot fallback、以及 resumed-snapshot request lookup fallback。
- [x] 补中文教程并提交，明确这一步是 “durable manager state foundation”，不是 websocket/bridge/live attach 承诺。
- [x] 在 websocket / bridge 之前，先补一个 transport-neutral 的 manager-side session view。当前 `xagents-core` 已新增 `RemoteManagerSessionView + RemoteManagerAttachAdmissionView`，runtime 也已补 `inspect_remote_manager_session_view(session_id, actor_role)`，把 `RemoteControlSessionSnapshot` 与 actor-role-specific attach admission 投影收成同一条稳定读面，供后续 websocket/bridge 直接消费，而不泄露 runtime-only handle。
- [x] 在这条 manager-side session view 之上，先补一个 transport-neutral 的 manager-side bridge shell，避免 future websocket/bridge 自己手拼 “open view + forward request + apply cancel + refresh view”。当前 `xagents-core` 已新增 `RemoteManagerRequestResult + RemoteManagerCancelResult`，runtime 也已补 `open_remote_manager_bridge(...)`、`apply_remote_manager_request(...)`、`apply_remote_manager_cancel(...)` 三个薄 wrapper；它们只复用既有 `inspect_remote_manager_session_view(...)`、`forward_remote_control_request(...)`、`apply_remote_control_cancel(...)` 与 persisted request state，不引入新 transport/store/protocol。
- [x] 在这条 manager-side bridge shell 之上，再补一个 transport-neutral 的 bridge message contract 和 runtime handler，先把 future websocket/bridge 需要的 message-level shell 固定下来。当前 `xagents-core` 已新增 `RemoteManagerBridgeInboundMessage + RemoteManagerBridgeOutboundMessage`，runtime 也已补 `handle_remote_manager_bridge_message(...)`，并且 `xagents-protocol` 的 schema bundle 现在已把这两个 message contract 追加导出；整条路径把 `open_remote_manager_bridge(...)`、`apply_remote_manager_request(...)`、`apply_remote_manager_cancel(...)` 收口到同一条 manager-facing message dispatch path，并继续复用既有 durable session view、request record 与 persisted restart fallback。
- [ ] 在这条 manager-side bridge message shell 稳定后，再继续 websocket / bridge transport、cross-process live forwarding、或 richer remote manager attach 语义。
- [ ] 若后续要做真正的 cross-process request lookup / live attach，再决定是否需要 session index、manager daemon 或 transport ownership recovery；本 phase 不提前承诺。

完成标准：

- standalone runtime 至少能从 persisted session snapshot 里恢复 session-scoped remote request 观察面。
- request-id 读面不再完全依赖单进程 live registry。
- 本阶段不引入 websocket server/client、不扩 bridge protocol、不声称 cross-process live attach。

建议验证：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

## 冻结规则

以下工作暂停，除非有已落地的主线行为作为前置原因：

- `protocol/schema` 纯 helper 清理
- `protocol/schema` 纯 registry / shape / entry 表达式重构
- 不改变 runtime 行为的 protocol-only 测试瘦身
- 仅新增 query/group-by/aggregate 维度但不改变主行为的分析面扩张

## 每次执行规则

每次继续推进时，先选本文中的一个未完成 checklist 项。

提交必须包含：

- 对应代码或文档改动
- 本文 checklist 状态更新
- `tutorials/commit/NNNN-*.md`
- targeted tests 或明确说明为什么本次只需要文档验证

如果某项实现发现方向不对，不要直接删除 checklist；改成更准确的执行项，并在教程里解释原因。
