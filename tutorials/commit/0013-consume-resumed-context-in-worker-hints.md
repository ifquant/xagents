# 0013: 在恢复后的自然语言 turn 中消费 resumed context

## 背景

上一版已经有 `continue_session`，恢复后的会话也会把 `SessionResumed` 和 `ContextWindowRestored` 写进事件流。但那一版还有一个明显缺口：恢复上下文虽然存在，却只被记录，没有真正影响后续执行。

这意味着 resumed turn 在行为上和全新 turn 仍然几乎一样，`context_summary` 还没有进入执行路径。

## 主要目标

这次提交主要做两件事：

1. 让恢复后的自然语言输入真正消费 `context_summary`
2. 保持显式工具前缀路径不受影响

## 改动概览

本次改动包括：

- 扩展 `PlannedTurn::Worker`，携带 `resumed_summary` 和 `resumed_active_event_count`
- `CoordinatorObservation::ResumedInput` 在派发 worker 时，会把恢复上下文一起下发
- `build_tool_call` 对非工具前缀输入生成新的 placeholder shell 命令，内容会包含：
  - `resumed context summary`
  - `active events`
  - 当前用户请求
- `shell:`、`search:`、`fs:*` 等显式工具输入仍按原路径执行
- 新增测试，验证恢复后的自然语言 turn 输出里确实带有上下文提示

## 关键知识

### 1. 为什么先只影响自然语言输入

显式工具前缀本来就已经表达了清晰意图，例如：

- `shell:...`
- `search:...`
- `fs:read:...`

对这类输入，恢复上下文更适合影响 planner，而不是直接改写工具调用。反过来，裸文本输入本来就走 placeholder 路径，先把 resumed context 注入这里，既能证明上下文被真正消费，又不会污染已有显式工具语义。

### 2. 为什么这是“消费上下文”，不是“改文案”

关键不在于多打印了一句 summary，而在于 resumed context 已经进入了 worker 的默认执行输入。也就是说，恢复后的执行路径不再和全新无状态输入完全一样，这才算真正开始把恢复上下文接进执行链路。

### 3. 为什么还不算最终方案

现在的实现仍然是一个过渡层：

- coordinator 知道自己在 resumed turn
- worker placeholder 会看到 summary 和 active window

但真正理想的状态应该是：

- planner prompt 直接消费 summary
- policy 根据 active window 决定是否还要搜索、回读、或压缩
- 不同 profile 可以有不同恢复策略

所以这一步是“让上下文开始起作用”，不是“最终 planner 已经完成”。

## 补充知识

在增量演进 runtime 时，一个很稳的策略是先让上下文进入最便宜、最可验证的路径，再逐步接入更核心的规划逻辑。这样每一步都能清楚证明“上下文确实被用了”，而不是只存在于结构体里。

## 验证

本次提交用这些命令验证：

```bash
cargo test
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles run --profile coding-default "search:needle:content"
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state continue <session-id> --profile coding-default "what should we do next"
```

第二步的输出应包含：

- `resumed context summary:`
- `active events:`
- `request: what should we do next`

## 未覆盖项

这次还没有做：

- 用 resumed context 重建真正的 planner prompt
- 不同 tool 路径下的 context-aware routing
- 基于 summary 的动态 policy 选择
- profile 级的恢复策略差异
- 更真实的 LLM / brain 驱动恢复后规划
