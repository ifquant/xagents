# 0475: 基于 gap list 重排 `claude-code-best` 主线执行包

本次提交不继续新增 runtime 行为，而是把最近的重审结果正式收进唯一主线计划，给后续并行执行提供稳定边界。

## 为什么要做这一步

前面一段时间，`xagents` 在 runtime 主链上已经连续补了很多 same-process control surface：

- live handle
- attach / reconnect admission
- reconnect ownership claim
- claim-aware interrupt

这些改动本身没有错，但重审后可以看到，当前真正还大的 gap 已经不在这条小 patch 线上，而在三块更大的结构差距：

1. `xagents` 还没有“命令系统即运行时入口”的中间层。
2. `xagents` 还没有独立的 control request lifecycle。
3. `xagents` 还没有统一的 stop / orchestration hook 落点。

如果不把主计划重排，后续继续开发时就很容易顺着最近的 runtime patch 惯性往前补，而不是围绕 `claude-code-best` 的真正主线缺口推进。

## 这次改了什么

只更新了主计划文档：

- `notes/claude-code-best-mainline-plan.md`

新增了一段 `Gap-Driven 并行执行重排`，明确写出：

- 当前真正的三条大缺口
- 新的三包拆分方式
- 并发规则和依赖边界

并补了三个新的 phase：

- `Phase 33: Command Abstraction Foundation`
- `Phase 34: Control Request Foundation`
- `Phase 35: Stop / Orchestration Hook Foundation`

每个 phase 都写了：

- checklist
- 完成标准
- 建议验证命令

这样后续不需要再把 `gap-list`、`reaudit-plan`、`mainline-plan` 三份文档来回拼起来读；真正执行时只要沿主计划往下打勾即可。

## 为什么这样拆

这次拆分不是按文件平均分，而是按“写面 ownership + 依赖顺序”来分：

- `Package A` 只管 command abstraction
- `Package B` 只管 control request foundation
- `Package C` 只管 stop / orchestration hook foundation

并且明确了：

- `Package A` 和 `Package B` 可以并发
- `Package C` 等前两者稳定后再进入主实现
- `protocol/schema`、query aggregate、CLI 文案都只做被动配套

这能减少 subagent 并发时对同一段 runtime helper 的冲突。

## 这一步没有做什么

这次没有：

- 修改 `crates/runtime`
- 修改 `crates/core`
- 修改 `crates/session`
- 修改 `crates/cli`
- 新增任何 control-plane 协议或 command runtime 代码

它的作用只是把下一阶段的执行面重新摆正。

## 如何验证

因为这是文档重排提交，所以最低成本验证就够了：

```bash
git -C /Users/dev/workspace2/agents_research/xagents diff --check
```

同时人工检查主计划中的新 phase 是否满足：

- 边界不重叠
- 顺序可执行
- 能直接拿去做 subagent 拆分

## 后续怎么接

这次提交之后，下一轮实现就不该再从“再补一个 reconnect 小 patch”开始，而应直接进入：

1. `Phase 33` 的 command abstraction foundation
2. `Phase 34` 的 control request foundation

这两条线是当前最适合并发启动的第一轮。
