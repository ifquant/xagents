## 背景

前一段 `xagents` 一直沿着 runtime 主线推进，已经补了不少 session control 和 reconnect 细节。

这种推进方式本身没错，但有一个风险：如果一直顺着最近的小 phase 往前写，很容易把“当前最顺手的局部缺口”误当成“现在最重要的主线缺口”。  
这次提交的目的，就是停下来重新审核 `xagents` 和 `claude-code-best` 的真实差距，并把结果落成一份可执行的 gap list。

## 主要目标

这次不是实现新功能，而是做三件事：

- 写一份真正执行过的重审计划
- 对照 `claude-code-best` 的命令面、接口面、深层实现面
- 产出一份新的 gap list，给下一阶段重新排序

## 改动概览

- 新增 `notes/claude-code-best-reaudit-plan.md`
- 新增 `notes/claude-code-best-gap-list.md`

这两份文档分工不同：

- `reaudit-plan` 记录“这次怎么审、审了什么、哪些步骤已经完成”
- `gap-list` 记录“真正的差距在哪里、优先级怎么排、下一步不该怎么做”

## 关键知识

做这类“参考实现 vs 当前实现”的审计时，最容易犯的错误有两个：

1. 只看 README 或 feature 列表
2. 只看最近自己在做的模块

更稳的做法是把对照拆成三层：

- 命令面：用户和系统怎么进入运行时
- 接口面：控制请求、会话恢复、远端控制怎么组织
- 深层实现面：query loop、tool orchestration、stop lifecycle、状态机怎么跑

只有把这三层拆开，才能分清：

- 什么是表层差距
- 什么是控制面差距
- 什么是更深的 runtime 主线差距

## 补充知识

`claude-code-best` 这种仓库，一个很容易被低估的点是“命令系统”本身就是 runtime 架构的一部分。  
它不只是多几个 slash commands，而是把 prompt command、local command、local JSX command、forked execution、availability gating 都做成了一套统一类型系统。

所以如果只盯着“xagents 现在缺哪些命令”，就会把真正的差距看浅。  
更深的差距其实是：`xagents` 还没有一层自己的 first-class command abstraction。

## 验证

这次是审计与文档提交，没有新增代码路径。

执行过的验证是：

- 读取 `xagents` 当前主线计划与 README
- 读取 `claude-code-best` 的 `commands.ts`、`types/command.ts`、`query.ts`、`stopHooks.ts`、`toolOrchestration.ts`、`main.tsx`、`RemoteSessionManager.ts`
- 交叉对照 `xagents` 的 `crates/cli/src/main.rs` 与 `crates/runtime/src/lib.rs`

## 未覆盖项

- 这次没有把 gap list 直接展开成新的实现 phase
- 这次没有做新的 runtime / CLI / protocol 改动
- 这次没有处理 `claude-code-best` 的 UI/TUI 细节复刻
