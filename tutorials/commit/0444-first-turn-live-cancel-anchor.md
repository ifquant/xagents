# First-Turn Live Cancel Anchor

本提交继续补 `claude-code-best` runtime 主线里更底层的一条 interrupt 边界：首轮执行时的 live cancel anchor。

之前的 live cancellation 已经覆盖：

- pending approval 之后的 approve 执行
- `continue_session(...)` 重入后的 resumed tool 执行

但还有一个更底层的问题：如果 session 还在首轮运行、尚未写出 snapshot，旧实现的 `cancel_session(...)` 仍然会被 `cannot cancel session without snapshot` 卡住。

## 本次改动

### 增加 live session fence

runtime 现在会在 `run_session(...)` 进入真正主循环前，把当前 `session_id -> task_id` 注册到一个内部 live session registry。

这个 registry 只服务 runtime 内部，不是新的 public API。它记录的是：

- 当前 session 属于哪个 `task_id`
- 是否已经被标记为 cancelled
- 是否已经进入 terminalizing 边界

### cancel 不再依赖 snapshot 才能知道 task_id

`cancel_session(...)` 现在会先看 live session registry：

- 如果 session 还没有 snapshot，但已经进入 live runtime，就可以直接拿到 `task_id`。
- 这样就能写出 `SessionCancelled` + cancelled snapshot，而不是直接报错。

### cancelled return path 不再回读 store

上一轮在 Phase 18 已经暴露过一个并发 landmine：tool future 在 cancel 后如果再回读 store 取 cancelled snapshot，可能会撞上持久化写入时序。

这次统一改成：runtime 直接用内存里的 `session_id + task_id` 合成 cancelled handle。这样取消返回不再依赖 store reread 顺序。

## 新增测试

新增 runtime 测试 `cancel_session_interrupts_first_turn_before_snapshot_exists`：

1. 直接用已知 `session_id` / `task_id` spawn 私有 `run_session(...)`。
2. 让首轮 shell tool 先输出 `started`，然后 sleep，再尝试写 marker。
3. 在确认 `started` 已进入事件流且 `latest_snapshot` 仍然为空后，调用 `cancel_session(...)`。
4. 断言：
   - cancel 成功
   - 运行 future 返回 `Cancelled`
   - marker 没有出现
   - 最新 snapshot 为 `Cancelled`

这条测试锁住的是 runtime 内核能力，而不是 CLI 表层。因为真正缺的是“首轮 live session anchor”，不是“再加一个 cancel 命令”。

## 为什么还没公开 first-turn cancel API

本提交只解决 runtime 内部一致性。外部如果想在 `start_task(...)` 首轮运行时实时 cancel，仍然需要：

- 预分配或提前暴露 `session_id`
- 或者一个公开的 running handle / task handle

这是下一层接口设计，不应该和本次 runtime fence 混在一起。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib cancel_session_interrupts_first_turn_before_snapshot_exists
cargo test -p xagents-runtime --lib cancel_session_interrupts_in_flight_continue_session_tool_call
cargo test -p xagents-runtime --lib
cargo test
```
