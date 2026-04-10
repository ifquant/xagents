# 0015: 为 resumed turn 增加轻量 routing heuristic

## 背景

上一版已经能在恢复后的自然语言输入上重建 planner prompt，但 coordinator 还没有真正根据这份 prompt 改变路由。换句话说，planner prompt 已经存在，但默认行为还是“生成 prompt 后继续走占位执行”。

这一步先不做完整模型规划，而是补一层轻量 heuristic，让恢复后的自然语言输入至少可以被 coordinator 改写成更具体的工具路径。

## 主要目标

这次提交主要做三件事：

1. 让 resumed coordinator 能把部分自然语言请求改写成工具前缀
2. 让这次路由仍然建立在 rebuilt planner prompt 上
3. 保持显式工具前缀输入不受影响

## 改动概览

本次改动包括：

- 在 runtime 中新增 `plan_resumed_worker_prompt`
- 对恢复后的 plain-text 请求增加轻量路由规则：
  - `search for X` / `find X` -> `search:X:.`
  - `read PATH` / `open PATH` -> `fs:read:PATH`
  - `list PATH` -> `fs:list:PATH`
  - `repeat last output` / `show last output` -> 基于 rebuilt planner prompt 里的 `last final output` 生成 `shell:printf`
- `CoordinatorPlanned` 现在会记录这些被改写后的 instruction
- 新增测试，验证恢复后请求 `repeat last output` 会真正走到工具路径，而不是默认占位执行

## 关键知识

### 1. 为什么这一步仍然算“planner 层改动”

虽然现在是 heuristic，不是模型，但职责上它仍然属于 planner / coordinator 层，因为它回答的是：

- 这条请求应该走哪种工具路径
- 要不要把自然语言改写成结构化 instruction

这不是 executor 的职责，也不是 tool 自己的职责。

### 2. 为什么显式工具前缀要保持优先

如果用户已经明确输入：

- `shell:...`
- `search:...`
- `fs:...`

那就不应该再让 heuristic 去二次改写。这是为了保持命令语义稳定，否则一旦 planner 层改写显式输入，系统会变得不可预测。

### 3. 为什么 `repeat last output` 要依赖 planner prompt

这里不是简单缓存一个字段就完了，而是有意让 coordinator 从 rebuilt planner prompt 中提取 `last final output`。这样做是为了证明：

- planner prompt 不是只用于显示
- 后续路由可以真的建立在 prompt 重建结果上

这为以后换成模型规划保留了清晰演进路径。

## 补充知识

做 agent runtime 时，一个务实的演进方式是：先用 deterministic heuristic 把 planner 层职责钉住，再逐步把 heuristic 换成更强的模型决策。这样每一步都能验证边界是否正确，而不是一上来把“有没有 planner”与“planner 强不强”混为一谈。

## 验证

本次提交用这些命令验证：

```bash
cargo test
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles run --profile coding-default "shell:printf 'first run\n'"
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles continue <session-id> --profile coding-default "repeat last output"
```

第二步应直接输出上一次结果，而不是 placeholder 文案。

## 未覆盖项

这次还没有做：

- 基于模型的 routing
- 更复杂的 multi-step planning
- profile 级 heuristic 差异
- 对 summary 内容的更细粒度语义理解
- resumed routing 下的 budget inheritance 策略
