# 0417: 重审 `claude-code-best` 主线，暂停继续深挖 protocol/schema 收口

这次提交不是代码改动，而是一次主线校准。

最近一段我在 `xagents` 里连续做了很多 `crates/protocol` 的 schema contract 收口：helper 内聚、镜像接口删除、弱重复测试去掉。这些工作本身没有错，但它们解决的主要是“下游协议表达更干净”，而不是 `xagents` 当前最该推进的主线行为。

这次审计的目的，就是明确回答：

- `xagents` 现在应该继续顺着 `protocol/schema bundle` 往下走吗？
- 还是应该回到 `claude-code-best` 作为第一参考的 runtime 主链？

答案是后者。

## 1. 为什么说最近这段工作有偏线风险

仓库自己的正式文档其实已经写得很清楚：

- `AGENTS.md` 里写了：第一参考包含 `claude-code-best`
- `README.md` 里写了：当前参考优先级第一就是 `claude-code-best`
- `notes/rust-port-plan.md` 里写了：Phase 1 要优先复刻的是 runtime / session / tool orchestration / compaction boundary
- `notes/claude-code-best-breakdown.md` 里写了：重点是 query loop、tool orchestration、session/resume、compaction boundary，而不是 CLI 表层

但最近二十多条提交，几乎都集中在：

- `crates/protocol/src/lib.rs`

主题主要是：

- schema contract 内聚
- helper 去重
- shape/registry/entry 包装压缩
- protocol 测试瘦身

这说明注意力已经明显从“主链行为”滑到了“下游表达整理”。

## 2. 这不代表最近提交都错了

要区分两件事：

### 已提交的 protocol 收口是不是有效工作？

是。

它们让：

- schema bundle 的事实源更单一
- CLI/schema 守卫更一致
- protocol 测试更聚焦

所以这些提交不需要回滚。

### 这些工作是不是当前最该继续推进的主线？

不是。

它们更像：

- 已完成的下游收口
- 配套层整理
- 支线质量改进

而不是当前第一优先的 runtime 主链。

## 3. 重新确认 `claude-code-best` 主线到底是什么

这次重审只看四条主线：

### 1. turn / query loop 的执行组织

重点不是命令行参数有多像，而是：

- query turn 如何组织
- `continue` / `resume` 如何进入统一主链
- planner / worker / merge / persist 是否形成稳定闭环

### 2. tool orchestration 是否进入事件流

重点不是“有 shell/search 工具”就算完成，而是：

- 工具请求
- 工具执行
- 工具失败
- 工具完成

这些是否都进入 execution event，并能被 replay/trace 看见。

### 3. session / resume 是否已经是一等 runtime 能力

这条是 `claude-code-best` 给 `xagents` 的核心启发之一。

resume 不应该只是 CLI 的附加命令，而应该是 runtime 基本能力。

### 4. compaction 是否进入行为边界

如果 compaction 只体现在：

- state 文件
- schema bundle
- 兼容性测试

那还不够。

真正的主线要求是：

- runtime 何时触发 compact
- planner / resume 如何消费 compact 结果
- compact 是否真正改变后续行为链

## 4. 当前应如何重新标线

这次文档把仓库工作重新标成三类：

### 主线

- `runtime`
- `session`
- `brains`
- 直接影响 resume / planner / tool orchestration 的行为改动
- resumed-confirmation / stop-aware 中仍然真正改 runtime 行为的部分

### 支线

- `cli`
- `protocol`
- README / tutorial

前提是它们只是暴露和验证主线能力，而不是自己长成新的优先级中心。

### 偏线

- 只为了让 `schema bundle` 更纯而继续做表达式收口
- 只为了去掉 helper/registry/shape 包装而继续重构 protocol
- 只为了让 protocol 测试更短而继续瘦身

这些工作保留已做成果，但现在暂停继续扩展。

## 5. 下一阶段该恢复推进什么

审计文档里给了三个恢复推进主题：

### 1. query / turn 主循环与 `resume/continue` 边界审计

先重新确认 `xagents` 的 query/runtime 主链还有哪些行为缺口。

### 2. tool orchestration 在 execution event 中的完整性审计

不要只看工具存在，要看它是否真的进入主链和 replay。

### 3. compaction 从“落盘能力”到“行为边界”的差距审计

这是最容易被误判成“已经做了”的部分，但主线要求比“有文件、有 schema”高得多。

## 6. 这次提交的实际改动

新增文档：

- `notes/claude-code-best-mainline-audit.md`

这份文档明确写了：

- `claude-code-best` 主线能力清单
- `xagents` 已对齐部分
- `xagents` 明显偏线部分
- 新的执行顺序
- 暂停继续推进的下游清理线

这次没有改：

- `runtime`
- `brains`
- `session`
- `protocol`
- `cli`

也没有去回滚最近的 protocol 提交。

## 7. 验证

这次是非代码审计提交，验证重点是事实核对，而不是运行行为变化：

```bash
git -C /Users/dev/workspace2/agents_research/xagents log --oneline -- crates/protocol/src/lib.rs | head -n 30
git -C /Users/dev/workspace2/agents_research/xagents log --oneline -- crates/runtime/src/lib.rs crates/brains/src/lib.rs crates/session/src/lib.rs | head -n 30
cargo fmt --check
```

## 8. 一个重要判断

以后如果再问“还能不能继续大粒度推进”，先看自己推进的是哪条线。

如果推进的是：

- runtime 行为
- session / resume
- tool orchestration
- compaction 行为边界

那就是主线。

如果推进的是：

- protocol helper 再少一层
- schema contract 再纯一点
- protocol 测试再短一点

那大概率已经不在当前最优先主线上了。
