# Claude Code Best Mainline Alignment Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a runtime in-loop compaction checkpoint so `xagents` moves closer to the `claude-code-best` query/runtime mainline, where compaction is a behavior boundary rather than only a final persistence checkpoint.

**Architecture:** Keep the existing `CompactionHook` contract and `SessionCompaction` storage format. Extract the current `finalize_session(...)` compaction write sequence into one reusable runtime helper, call it after completed turns in `run_session(...)`, and keep `finalize_session(...)` as a final snapshot writer that reuses the same helper without duplicating a checkpoint for the same completed-turn window.

**Tech Stack:** Rust workspace, Tokio async tests, `xagents-runtime`, `xagents-session`, JSONL session store, existing `CompactionRequested -> write_compaction -> CompactionCompleted` event semantics.

---

## Source Context

Primary plan source: `/Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md`.

Primary reference source: `/Users/dev/workspace2/agents_research/claude-code-best`.

Relevant reference facts:

- `/Users/dev/workspace2/agents_research/claude-code-best/CLAUDE.md` names `src/query.ts` as the conversation turn loop and `src/QueryEngine.ts` as the lifecycle owner for conversation state, compaction, history snapshots, attribution, and turn bookkeeping.
- `/Users/dev/workspace2/agents_research/claude-code-best/src/query.ts` runs compaction inside the query flow around `query_autocompact_start` / `query_autocompact_end`, then continues the current query with post-compact messages.
- `/Users/dev/workspace2/agents_research/claude-code-best/src/QueryEngine.ts` records `compact_boundary` messages and releases pre-compaction messages from active memory after a boundary.

Relevant `xagents` facts:

- `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs` already has `CompactionHook`, `CompactionPlan`, `NoopCompactionHook`, and `HistoryWindowCompactionHook`.
- `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs` currently writes compaction only inside `finalize_session(...)`.
- `/Users/dev/workspace2/agents_research/xagents/crates/session/src/lib.rs` already consumes latest compaction through `SessionRecord::resumed_context()` and `ResumedContext::planner_prompt_for(...)`.
- `/Users/dev/workspace2/agents_research/xagents/crates/core/src/lib.rs` already has `ExecutionEvent::CompactionRequested`, `ExecutionEvent::CompactionCompleted`, `SessionSnapshot::last_compaction_seq`, and `SessionCompaction::memory_packet`.

## Files And Responsibilities

- Modify `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`: add in-loop compaction checkpoint helper, wire it into `run_session(...)`, reuse it in `finalize_session(...)`, and add runtime tests.
- Modify `/Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md`: check off completed Phase 1 checklist items after tests pass.
- Create `/Users/dev/workspace2/agents_research/xagents/tutorials/commit/0423-runtime-in-loop-compaction-checkpoint.md`: Chinese tutorial for the implementation commit.
- Do not modify `/Users/dev/workspace2/agents_research/xagents/.gitignore`; it has unrelated local changes.
- Do not modify `/Users/dev/workspace2/agents_research/xagents/crates/protocol`; protocol-only work is frozen unless a later mainline behavior requires first-class schema exposure.
- Do not modify `/Users/dev/workspace2/agents_research/claude-code-best`; it is a read-only reference for this plan.

## Task 1: Add Failing Runtime Tests

**Files:**

- Modify: `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`

- [ ] **Step 1: Insert a test proving compaction can happen from the runtime loop**

Add this test immediately after `search_turn_can_schedule_follow_up_read` in `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`:

```rust
    #[tokio::test]
    async fn runtime_turn_checkpoint_prevents_duplicate_finalize_checkpoint() {
        let dir = tempdir().expect("tempdir");
        let content_dir = dir.path().join("content");
        tokio::fs::create_dir_all(&content_dir)
            .await
            .expect("create content dir");
        let file = content_dir.join("sample.txt");
        tokio::fs::write(&file, "needle value")
            .await
            .expect("write");
        let runtime = runtime_for(&dir);

        let handle = runtime
            .start_task(
                "search:needle:content".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");

        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CompactionRequested { reason, .. }
                if reason == "runtime turn compaction checkpoint"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CompactionRequested { reason, .. }
                if reason == "finalize session compaction checkpoint"
        )));
        assert_eq!(
            resumed
                .latest_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.last_compaction_seq),
            resumed.latest_compaction.as_ref().map(|compaction| compaction.seq)
        );
    }
```

- [ ] **Step 2: Strengthen the existing resume memory-packet test**

In `resume_context_carries_queue_aware_memory_packet`, after the `start_task(...)` block and before `let context = runtime.resume_context(...)`, insert:

```rust
        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CompactionRequested { reason, .. }
                if reason == "runtime turn compaction checkpoint"
        )));
```

- [ ] **Step 3: Run the two tests and confirm both fail before implementation**

Run:

```bash
cargo test -p xagents-runtime --lib runtime_turn_checkpoint_prevents_duplicate_finalize_checkpoint
cargo test -p xagents-runtime --lib resume_context_carries_queue_aware_memory_packet
```

Expected result before implementation:

```text
runtime_turn_checkpoint_prevents_duplicate_finalize_checkpoint ... FAILED
resume_context_carries_queue_aware_memory_packet ... FAILED
```

Both tests should fail because only `"finalize session compaction checkpoint"` is currently emitted.

## Task 2: Extract A Reusable Compaction Checkpoint Helper

**Files:**

- Modify: `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`

- [ ] **Step 1: Add `try_compaction_checkpoint(...)` before `finalize_session(...)`**

Insert this method in `impl AgentRuntime`, immediately before `async fn finalize_session(...)`:

```rust
    async fn try_compaction_checkpoint(
        &self,
        session_id: &SessionId,
        events: &mut Vec<ExecutionEvent>,
        turns_completed: u32,
        final_output: &str,
        reason: &str,
        last_compacted_turns_completed: &mut Option<u32>,
        last_compaction_seq: &mut Option<u64>,
    ) -> Result<()> {
        if last_compacted_turns_completed.is_some_and(|last| last == turns_completed) {
            return Ok(());
        }

        let Some(plan) = self
            .compaction_hook
            .compact(events, turns_completed, final_output)
            .await?
        else {
            return Ok(());
        };

        let request_seq = events.len() as u64 + 1;
        let requested = ExecutionEvent::CompactionRequested {
            upto_seq: request_seq - 1,
            reason: reason.to_string(),
        };
        self.session_store.append(session_id, &requested).await?;
        events.push(requested);

        let compaction = SessionCompaction {
            session_id: session_id.clone(),
            seq: request_seq,
            source_event_count: events.len() as u64,
            active_events_from_seq: plan.active_events_from_seq,
            turns_compacted: turns_completed,
            summary: plan.summary.clone(),
            memory_packet: Some(plan.memory_packet.clone()),
        };
        let _artifact_v2 = CompactionArtifactV2 {
            memory_packet: plan.memory_packet,
            active_events_from_seq: plan.active_events_from_seq,
            source_event_count: events.len() as u64,
        };
        self.session_store.write_compaction(&compaction).await?;

        let completed = ExecutionEvent::CompactionCompleted {
            upto_seq: compaction.source_event_count,
            summary: plan.summary,
        };
        self.session_store.append(session_id, &completed).await?;
        events.push(completed);
        *last_compacted_turns_completed = Some(turns_completed);
        *last_compaction_seq = Some(compaction.seq);
        Ok(())
    }
```

- [ ] **Step 2: Replace the compaction block inside `finalize_session(...)`**

Change the `finalize_session(...)` signature from:

```rust
    async fn finalize_session(
        &self,
        session_id: &SessionId,
        task_id: &TaskId,
        events: &mut Vec<ExecutionEvent>,
        state: ExecutionState,
        final_output: String,
        turns_completed: u32,
    ) -> Result<()> {
```

to:

```rust
    async fn finalize_session(
        &self,
        session_id: &SessionId,
        task_id: &TaskId,
        events: &mut Vec<ExecutionEvent>,
        state: ExecutionState,
        final_output: String,
        turns_completed: u32,
        last_compacted_turns_completed: &mut Option<u32>,
        last_compaction_seq: &mut Option<u64>,
    ) -> Result<()> {
```

Then replace the whole local block beginning with `let mut last_compaction_seq = None;` and ending with `last_compaction_seq = Some(compaction.seq);` with this call:

```rust
        self.try_compaction_checkpoint(
            session_id,
            events,
            turns_completed,
            &final_output,
            "finalize session compaction checkpoint",
            last_compacted_turns_completed,
            last_compaction_seq,
        )
        .await?;
```

- [ ] **Step 3: Keep snapshot linkage to the latest compaction**

In the `SessionSnapshot` construction inside `finalize_session(...)`, keep the field as:

```rust
                last_compaction_seq: *last_compaction_seq,
```

This preserves a runtime-loop compaction sequence in the final snapshot when `finalize_session(...)` correctly skips a duplicate checkpoint for the same turn count.

- [ ] **Step 4: Run a narrow compile check**

Run:

```bash
cargo test -p xagents-runtime --lib history_window_compaction_preview_truncates_utf8_safely
```

Expected result at this intermediate point:

```text
test result: ok. 1 passed
```

If this command fails with missing arguments at `finalize_session(...)` call sites, continue to Task 3; the signature change is intentionally not fully wired until that task.

## Task 3: Wire Checkpoints Into `run_session(...)`

**Files:**

- Modify: `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`

- [ ] **Step 1: Initialize compaction tracking in `run_session(...)`**

After `let mut turns_completed = initial_turns_completed;`, insert:

```rust
        let mut last_compacted_turns_completed = resumed_context
            .as_ref()
            .and_then(|context| context.summary.as_ref().map(|_| context.turns_completed));
        let mut last_compaction_seq: Option<u64> = None;
```

- [ ] **Step 2: Pass tracking state into every `finalize_session(...)` call**

Run:

```bash
rg -n "finalize_session\\(" crates/runtime/src/lib.rs
```

Expected call sites before this step:

```text
4063:            self.finalize_session(
4104:            self.finalize_session(
4143:            self.finalize_session(
5392:        self.finalize_session(
5409:    async fn finalize_session(
```

For each call site, add the two new arguments after `turns_completed`:

```rust
                turns_completed,
                &mut last_compacted_turns_completed,
                &mut last_compaction_seq,
```

For the final call near the end of `run_session(...)`, use the same two arguments:

```rust
            turns_completed,
            &mut last_compacted_turns_completed,
            &mut last_compaction_seq,
```

- [ ] **Step 3: Add checkpoint calls after every completed turn**

After each `turns_completed += 1;` that follows a persisted `ExecutionEvent::TurnCompleted`, insert:

```rust
                    self.try_compaction_checkpoint(
                        &session_id,
                        &mut events,
                        turns_completed,
                        &final_output,
                        "runtime turn compaction checkpoint",
                        &mut last_compacted_turns_completed,
                        &mut last_compaction_seq,
                    )
                    .await?;
```

For branches whose indentation level is not inside a `match` arm, use the same call with indentation adjusted to the surrounding block:

```rust
            self.try_compaction_checkpoint(
                &session_id,
                &mut events,
                turns_completed,
                &final_output,
                "runtime turn compaction checkpoint",
                &mut last_compacted_turns_completed,
                &mut last_compaction_seq,
            )
            .await?;
```

The call must appear before `continue`, `break`, or branch-specific failure handling that leaves the current loop iteration.

- [ ] **Step 4: Confirm no completed-turn branch was missed**

Run:

```bash
rg -n "turns_completed \\+= 1;" crates/runtime/src/lib.rs
```

Expected review rule:

- Every occurrence inside `run_session(...)` is followed by `try_compaction_checkpoint(...)` before leaving that branch.
- Occurrences outside `run_session(...)` are not changed.

- [ ] **Step 5: Confirm duplicate prevention still allows later-turn checkpoints**

Run:

```bash
rg -n "last_compacted_turns_completed|last_compaction_seq|try_compaction_checkpoint" crates/runtime/src/lib.rs
```

Expected review rule:

- `last_compacted_turns_completed` is initialized once in `run_session(...)`.
- `last_compaction_seq` is initialized once in `run_session(...)`.
- Runtime turn calls use reason `"runtime turn compaction checkpoint"`.
- Finalize uses reason `"finalize session compaction checkpoint"`.
- `SessionSnapshot.last_compaction_seq` receives `*last_compaction_seq`.

## Task 4: Validate Runtime And Resume Behavior

**Files:**

- Modify: `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`

- [ ] **Step 1: Run the new runtime checkpoint test**

Run:

```bash
cargo test -p xagents-runtime --lib runtime_turn_checkpoint_prevents_duplicate_finalize_checkpoint
```

Expected result:

```text
runtime_turn_checkpoint_prevents_duplicate_finalize_checkpoint ... ok
```

- [ ] **Step 2: Run the queue-aware resume memory test**

Run:

```bash
cargo test -p xagents-runtime --lib resume_context_carries_queue_aware_memory_packet
```

Expected result:

```text
resume_context_carries_queue_aware_memory_packet ... ok
```

- [ ] **Step 3: Run the runtime library tests**

Run:

```bash
cargo test -p xagents-runtime --lib
```

Expected result:

```text
test result: ok.
```

- [ ] **Step 4: Run the session library tests**

Run:

```bash
cargo test -p xagents-session --lib
```

Expected result:

```text
test result: ok.
```

- [ ] **Step 5: Run formatting check**

Run:

```bash
cargo fmt --check
```

Expected result:

```text
```

`cargo fmt --check` prints no output when formatting is already correct.

## Task 5: Update The Single Mainline Checklist And Tutorial

**Files:**

- Modify: `/Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md`
- Create: `/Users/dev/workspace2/agents_research/xagents/tutorials/commit/0423-runtime-in-loop-compaction-checkpoint.md`

- [ ] **Step 1: Check off Phase 1 completed items**

In `/Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md`, change these Phase 1 checklist items from unchecked to checked:

```markdown
- [x] 在 `runtime` 主循环中增加受 `CompactionHook` 控制的运行中 checkpoint。
- [x] 避免重复 compact 同一事件窗口。
- [x] 保持默认 `NoopCompactionHook` 行为不变。
- [x] 复用现有 `CompactionRequested -> write_compaction -> CompactionCompleted` 事件/落盘语义。
- [x] 补 runtime 测试：多 turn session 在 finalize 前能写出 compaction。
- [x] 补 resume 测试：运行中 compaction 生成的 memory packet 能被 `resume_context` 和 planner prompt 消费。
```

Leave this item unchecked until the tutorial file exists:

```markdown
- [ ] 补中文教程并提交。
```

- [ ] **Step 2: Create the Chinese tutorial**

Create `/Users/dev/workspace2/agents_research/xagents/tutorials/commit/0423-runtime-in-loop-compaction-checkpoint.md` with this content:

```markdown
# 0423 - Runtime 运行中 Compaction Checkpoint

## 背景

`xagents` 当前主线目标是先对齐 `claude-code-best` 的 runtime 行为链，而不是继续扩展 `protocol/schema` 下游清理。`claude-code-best` 的 `query.ts` 会在查询循环里执行自动压缩，并让当前 query 继续使用压缩后的上下文。`xagents` 此前已经能保存和消费 `SessionCompaction`，但触发点主要在 `finalize_session(...)`。

这次改动把 compaction checkpoint 接进 `run_session(...)` 的 turn loop，让长会话不必等到结束时才产生 compact memory。

## 主要目标

- 复用现有 `CompactionHook`，不新增协议类型。
- 复用现有 `CompactionRequested -> write_compaction -> CompactionCompleted` 事件顺序。
- 在每个 turn 完成后尝试 checkpoint。
- 防止同一个 `turns_completed` 窗口在 runtime loop 和 finalize 阶段重复 compact。
- 保持默认 `NoopCompactionHook` 行为不变。

## 改动概览

- 在 `crates/runtime/src/lib.rs` 增加 `try_compaction_checkpoint(...)`。
- 在 `run_session(...)` 中跟踪最近 compact 的 turn 数和 compaction seq。
- 在完成 turn 后调用运行中 checkpoint。
- 在 `finalize_session(...)` 中复用同一个 helper，并把最新 compaction seq 写回 snapshot。
- 增加 runtime 测试覆盖运行中 checkpoint 和 resume memory packet 消费。

## 关键知识

`SessionCompaction` 不是单纯的归档文件。`crates/session/src/lib.rs` 的 `SessionRecord::resumed_context()` 会读取 latest compaction，把 summary、active event window 和 memory packet 变成下一轮 planner prompt 的输入。

因此 compaction 的关键不是“写了一个 summary 文件”，而是它是否能改变后续 resume / continue 的行为输入。

## 补充知识

`cargo fmt --check` 成功时通常没有输出。脚本化验证时不要把“没有输出”误判为没有运行；要看命令退出码。

## 验证

```bash
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
```

## 未覆盖项

- 没有新增 `protocol/schema` 字段。
- 没有改变 CLI 命令入口。
- 没有实现 `claude-code-best` 的完整 context collapse / reactive compact 机制。
```

- [ ] **Step 3: Check off the tutorial item after the file is written**

In `/Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md`, change:

```markdown
- [ ] 补中文教程并提交。
```

to:

```markdown
- [x] 补中文教程并提交。
```

## Task 6: Final Verification And Commit

**Files:**

- Modify: `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`
- Modify: `/Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md`
- Create: `/Users/dev/workspace2/agents_research/xagents/tutorials/commit/0423-runtime-in-loop-compaction-checkpoint.md`

- [ ] **Step 1: Run the implementation validation set**

Run:

```bash
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
```

Expected result:

```text
xagents-runtime: test result: ok.
xagents-session: test result: ok.
cargo fmt --check: no output
```

- [ ] **Step 2: Inspect the diff without the unrelated `.gitignore`**

Run:

```bash
git diff -- crates/runtime/src/lib.rs notes/claude-code-best-mainline-plan.md tutorials/commit/0423-runtime-in-loop-compaction-checkpoint.md
git status --short
```

Expected status shape:

```text
 M .gitignore
 M crates/runtime/src/lib.rs
 M notes/claude-code-best-mainline-plan.md
?? tutorials/commit/0423-runtime-in-loop-compaction-checkpoint.md
```

The `.gitignore` line is unrelated local state and must not be staged.

- [ ] **Step 3: Commit only the implementation files**

Run:

```bash
git add crates/runtime/src/lib.rs notes/claude-code-best-mainline-plan.md tutorials/commit/0423-runtime-in-loop-compaction-checkpoint.md
git commit -m "runtime: add in-loop compaction checkpoint" -m "Why: claude-code-best treats compaction as part of the query/runtime behavior boundary, while xagents only checkpointed at session finalization." -m "Changes: reuse the runtime compaction event/write sequence from both turn-loop checkpoints and finalization, prevent duplicate compaction for the same completed-turn window, update the mainline checklist, and add the Chinese commit tutorial." -m "Verification: cargo test -p xagents-runtime --lib; cargo test -p xagents-session --lib; cargo fmt --check." -m "Not included: protocol/schema changes, CLI entry changes, and full context-collapse/reactive-compact parity."
```

- [ ] **Step 4: Confirm the commit excluded `.gitignore`**

Run:

```bash
git status --short
```

Expected result:

```text
 M .gitignore
```

## Follow-Up Execution Queue

After this plan is implemented and committed, continue from `/Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md` in this order:

- Phase 2: decide and document whether `resume` remains a read-only restore entry or gains a runtime continuation API.
- Phase 3: add tool orchestration control signals only when runtime/planner behavior consumes them.
- Phase 4: update `protocol`, `cli`, and README only as passive support for already-landed runtime/session/tool behavior.

## Self-Review

Spec coverage:

- The plan implements Phase 1 from `/Users/dev/workspace2/agents_research/xagents/notes/claude-code-best-mainline-plan.md`.
- It keeps `NoopCompactionHook` unchanged because the new helper still calls the existing hook and writes nothing when it returns `None`.
- It reuses existing compaction event and storage semantics.
- It includes runtime and resume-context tests.
- It keeps `protocol/schema` frozen.

Type consistency:

- `try_compaction_checkpoint(...)` uses existing `SessionId`, `ExecutionEvent`, `SessionCompaction`, `CompactionArtifactV2`, and `Result<()>` types from `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`.
- `last_compacted_turns_completed` and `last_compaction_seq` are local runtime state and do not require public protocol changes.
- The expected event reason strings are exact string literals used by the implementation steps and tests.
