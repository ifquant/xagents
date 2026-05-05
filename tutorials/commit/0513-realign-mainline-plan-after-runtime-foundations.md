# 0513: 在 runtime 基础层收口后重排主线计划

本提交不改运行时代码，只重排主线计划。

## 为什么要重排

最近一串提交已经把 Phase 33-35 的基础层补得比较完整了：

- runtime command 已经有第一条真实竖切片；
- control request 已经有 transport-neutral typed lifecycle；
- `post_turn` hook、generation-scoped command queue、deferred cancel 和同进程 control family 也都已经落地。

继续沿旧计划往下读，会出现两个问题：

1. 文档里还残留着一些“继续深挖 same-process reconnect 小 patch”的开放 TODO。
2. 真正更大的差距已经变成 `claude-code-best` 的三条主线：
   - command runtime family
   - transport / remote control plane
   - richer stop lifecycle + tool orchestration

所以这次不是补一个新 helper，而是把主线计划重新对齐到当前真实状态。

## 这次改了什么

- 更新 `notes/claude-code-best-mainline-plan.md` 的状态结论：
  - 明确 Phase 33-35 已经形成基础层闭环。
  - 明确 same-process reconnect / session / pending approval 这条 runtime-only typed surface 现在视为“已收口基础设施”。
- 去掉旧的局部 deferred 方向：
  - 不再把跨进程 attach/reconnect control plane 留在 Phase 29-32 的尾部。
  - 不再把更高层 orchestration 的开放 TODO 挂在 Phase 34 里。
- 新增后续 Phase 36-39：
  - Phase 36: Runtime Command Family Expansion
  - Phase 37: Transport / Remote Control Plane Foundation
  - Phase 38: Richer Stop Lifecycle And Tool Orchestration
  - Phase 39: Thin Adapters After Mainline Semantics Stabilize

## 重排后的执行原则

新的顺序不是“继续哪里还没统一就补哪里”，而是：

1. 先把 runtime command 真正扩成 command family。
2. 再把 same-process control surface 升格成 transport-neutral control plane contract。
3. 同时让 richer stop / tool orchestration 开始吃到前两层基础设施。
4. 最后再做 CLI / docs / protocol 的薄适配。

这样能避免两个常见误区：

- 继续顺着 runtime-only helper 惯性打小 patch。
- 还没定清楚语义，就先扩 CLI / bridge 表层。

## 这次没做什么

- 没有改 `crates/runtime/src/lib.rs`
- 没有新增任何 CLI 命令
- 没有扩 `protocol/schema`
- 没有启动 websocket / remote manager 实现

这次只是把计划对齐到仓库当前已经走到的位置。

## 验证

这次是文档重排，最低验证是：

```bash
cargo fmt --check
git diff --check
```

另外需要人工确认：

- 主计划仍然只有一份：`notes/claude-code-best-mainline-plan.md`
- 教程编号连续，新增的是 `0513`
