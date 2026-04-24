# 0446: CLI session control surface

这次提交把已经存在于 runtime 里的 session control 能力，正式暴露到了 CLI。

## 背景

前面的阶段已经把这些行为做出来了：

- `cancel_session(...)`
- `approve_pending_tool_call(...)`
- `deny_pending_tool_call(...)`
- pending approval 可以从 `resume_context` 恢复

但 CLI 之前只有：

- `run`
- `continue`
- `resume`
- `trace`
- `trace-search`

这意味着 runtime 虽然已经有控制能力，操作者却还得自己去翻状态目录，拿到 `call_id` 后再从代码或测试里调用 API。这不算真正的一等 control surface。

## 这次做了什么

### 1. 新增三个 CLI 命令

- `cancel <session-id> --reason ...`
- `approve <session-id> <call-id> --profile ...`
- `deny <session-id> <call-id> --reason ... --profile ...`

它们都只是薄封装：

- 直接调用已有 runtime API
- 输出继续复用 `SessionHandle` 的三行格式
- 不新增新的 runtime 语义

这点很重要。因为这轮的目标是“公开已有主线能力”，不是再发明一套 CLI 专属控制逻辑。

### 2. `resume` 补充 pending approval 可见性

`resume` 仍然是只读入口，这一点没有变。

但如果 session 当前停在 pending approval，输出里现在会额外带：

- `pending_approval=true`
- `pending_call_id=...`
- `pending_tool_name=...`
- `pending_turn_index=...`
- `pending_trace_id=...`
- `pending_task_step_id=...`

这样操作者就能：

1. 先 `resume <session-id>`
2. 拿到 `pending_call_id`
3. 再执行 `approve` 或 `deny`

整个流程不需要再去读 JSONL 文件。

## 为什么 `approve` / `deny` 还要带 profile

这是这次刻意保留的边界。

`approve_pending_tool_call(...)` / `deny_pending_tool_call(...)` 不是单纯改一个状态位，而是要继续走 runtime 的执行和校验路径。runtime 还会复用 profile 做：

- tool allowlist 校验
- permission policy 校验
- planner/router 绑定校验

所以 CLI 这里不能偷懒，把 profile 从控制面里拿掉。

## 测试补了什么

这次主要补了 CLI 自己的稳定性测试：

- `resume` 输出里 pending approval 行是否稳定
- `deny` 没带 `--reason` 时是否按 clap 约束报错
- help 文案是否已经包含 `cancel` / `approve` / `deny`

runtime 行为本身没有新增，所以继续复用已有的 runtime 回归测试，不重复堆一套端到端控制测试。

## 这一步没做什么

这次还没有做：

- public live handle
- attach / reconnect
- 真正的 live control protocol

Phase 21 只是先把“已有 runtime control ability”变成可操作的 CLI surface。下一步如果继续往 `claude-code-best` 主线对齐，就该考虑更像 `QueryEngine` / bridge 的 live handle 与 reattach 设计了。
