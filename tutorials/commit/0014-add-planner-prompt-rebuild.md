# 0014: 为 resumed turn 增加 planner prompt rebuild

## 背景

上一版已经让恢复后的自然语言输入带上 `context_summary` 和 active window 提示，但那仍然更像 worker 侧的临时 hint，不够像真正的 planner 输入。

如果要继续往 Claude Code 风格靠，恢复上下文最好先被重建成一份明确的 planner prompt，然后再进入后续执行路径。

## 主要目标

这次提交主要做三件事：

1. 在 `ResumedContext` 上定义 planner prompt 重建方法
2. 让 resumed worker turn 明确携带 rebuilt planner prompt
3. 把这次 prompt rebuild 通过事件流记录下来

## 改动概览

本次改动包括：

- 在 `session` crate 的 `ResumedContext` 上新增 `planner_prompt_for(request)`
- 将 worker resumed 路径从 `resumed_summary` 升级为 `resumed_planner_prompt`
- 在 runtime 中新增 `PlannerPromptPrepared` 事件
- 恢复后的自然语言输入会先生成一份 planner prompt，再进入默认占位执行路径
- 补测试，验证输出和事件流都能看见这份 rebuilt planner prompt

## 关键知识

### 1. 为什么 planner prompt 要单独命名

`summary` 只是上下文材料的一部分，而 `planner prompt` 是“把材料整理成可执行决策输入”的结果。两者不应该混在一起，因为：

- summary 更像压缩后的历史记录
- planner prompt 更像下一轮要喂给规划器的工作上下文

把它们分开命名，后续接真实模型时会更清楚。

### 2. 为什么要有 `PlannerPromptPrepared` 事件

如果 planner prompt 只在内存里生成，那以后调试 resumed 行为时，很难判断到底有没有真的 rebuild 过。把这一步显式写成事件后，系统就能回答：

- 哪一轮做了 planner prompt rebuild
- 当时是否有 summary
- 当时 active event 数是多少
- prompt 的预览是什么

这能明显降低后续排查成本。

### 3. 为什么现在还只是“hook”

目前 rebuilt planner prompt 已经进入默认自然语言执行路径，但 coordinator 还没有真正根据它改变搜索、读文件、或 critic 策略。也就是说，这一步钉住的是“prompt rebuild 的存在与边界”，不是最终的 planner intelligence。

## 补充知识

做 agent runtime 时，一个实用做法是把“原始上下文材料”和“整理后的 planner 输入”分开建模。前者适合存储与回放，后者适合执行与决策。这样后续接模型、换 prompt 模板、加 profile 差异时，演进空间会大很多。

## 验证

本次提交用这些命令验证：

```bash
cargo test
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles run --profile coding-default "search:needle:content"
cargo run -p xagents-cli --manifest-path /Users/dev/workspace2/agents_research/xagents/Cargo.toml -- --state-dir /tmp/xagents-state --profiles-dir /Users/dev/workspace2/agents_research/xagents/profiles continue <session-id> --profile coding-default "what should we do next"
```

第二步输出应包含：

- `planner prompt:`
- `active events:`
- `request: what should we do next`

测试中还会验证事件流里出现 `PlannerPromptPrepared`。

## 未覆盖项

这次还没有做：

- coordinator 基于 rebuilt planner prompt 的真实 routing 决策
- tool selection 的 context-aware policy
- profile 级 planner prompt 模板差异
- 真实模型消费 planner prompt
- compact 后多层 prompt rebuild 规则
