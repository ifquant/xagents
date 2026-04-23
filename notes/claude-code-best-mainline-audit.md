# `claude-code-best` 主线重审

## 目的

这份审计只回答一个问题：

`xagents` 当前还应不应该继续沿最近的 `protocol/schema bundle` 清理线往下走，还是应该重新对齐到 `claude-code-best` 主线。

结论先写在前面：

- 需要重新对齐
- 最近这段 `protocol/schema bundle` 工作可以保留
- 但它应降级为下游收口线，暂时停止继续扩展
- 下一阶段应回到 `runtime / session / tool orchestration / compaction boundary` 主线

## 审计依据

本次只使用以下几类材料：

- 仓库本身的正式约束：`AGENTS.md`、`README.md`
- 既有架构计划：`notes/rust-port-plan.md`
- 既有参考拆解：`notes/claude-code-best-breakdown.md`
- 最近提交轨迹：`git log`
- `claude-code-best` 的 runtime 主链学习材料：
  - `learn/phase-1-startup-flow.md`
  - `learn/phase-2-conversation-loop.md`

不扩到 CLI 表层兼容、插件市场、完整 UI。

## `claude-code-best` 主线能力清单

按 `xagents` 当前阶段最该对齐的主线，只看四条。

### 1. turn / query loop 的执行组织

`claude-code-best` 的重点不是 CLI 表皮，而是围绕 query turn 的执行组织：

- 启动后根据 `--continue` / `--resume` 进入已存在 session
- 进入统一的 conversation/query 主链
- 在一轮里串起消息、工具、模型、持久化和后续状态

对 `xagents` 的要求不是复制命令表，而是保证：

- query turn 是 runtime 的中心行为
- `continue` / `resume` 不只是 CLI 参数，而是 runtime 头等能力
- planner / worker / merge / persist 的边界稳定可回放

### 2. tool orchestration 必须进入事件流

`claude-code-best` 把工具 schema 构建、工具调用、流式事件、完成/失败都放进主链。

对 `xagents` 来说，这条主线的关键不是“有工具就够了”，而是：

- 工具调用不是零散 helper
- 工具事件必须进入 execution event
- runtime 消费结构化 `ToolResult`
- session/replay 能重建工具链路

### 3. session / resume 是 runtime 基本能力

`claude-code-best` 的 `continue` / `resume` 和 query source、session storage 是绑定的。

对 `xagents` 来说，这意味着：

- resume 不是附加命令
- session log / snapshot / compaction 不是旁支基础设施
- resumed context 必须真正参与后续 planning / execution
- 崩溃恢复、历史回放、继续执行都属于主链

### 4. compaction 不能只停在 persistence/schema

`claude-code-best` 即使不展开所有 compact 算法，至少已经把 compact 放进了行为链路边界。

对 `xagents` 来说，这条要求是：

- compaction 不应只是“文件存在”
- runtime 要知道何时触发 compact
- resume / planner prompt rebuild 要真正消费 compact 结果
- session memory / compact hook 应属于行为链的一部分，而不只是导出 schema

## `xagents` 已对齐部分

以下内容仍然属于主线，且已经有实质实现。

### A. session / resume 底座已经是一等能力

从 README 和既有提交可以确认：

- 已有 `JSONL event log + snapshot + compaction`
- 已有 `resume` 与 `continue`
- 已有 `resume_context`
- 已有 planner prompt rebuild hook
- 已有 resumed coordinator routing heuristic
- 已有 `SessionMemoryPacket`
- 已有大量 legacy replay / compatibility 覆盖

这说明 `xagents` 已经不处在“还没把 session 当回事”的阶段。

### B. resumed confirmation / stop-aware 线仍然属于主线延伸

虽然这条线比最初的最小闭环更深，但它依然属于 runtime 主线，而不是纯分析层。

原因是它直接影响：

- resume 后的 direct-resume 与 planner fallback
- coordinator routing
- planning artifact 的 queue action
- session replay / trace 对行为的恢复

因此：

- `runtime`
- `brains`
- `session`

里围绕 resumed confirmation / stop-aware typed signal 的工作，仍应视为主线延伸，而不是噪声。

### C. tool orchestration 已经进入结构化事件流

仓库已经有：

- `tool_call`
- `tool_result`
- execution event
- tool failure observation
- replay / trace summary

这部分说明主链不是空白，只是还需要继续围绕 runtime 行为推进，而不是只围绕 schema 导出继续内聚。

## 明显偏线部分

最近一段提交已经出现明显 drift，核心特征是：

- 提交高度集中在 `crates/protocol/src/lib.rs`
- 主题主要是 schema contract 内聚化、helper 去重、测试去重
- 这条线几乎不再改变 runtime 行为
- 它更多是在压缩下游协议整理成本

从最近提交记录可以直接看到，这段历史几乎是一串连续的 `protocol:` 提交，例如：

- `remove schema bundle shape group constants`
- `collapse schema bundle shape enum`
- `remove schema object wrapper`
- `remove schema value middle helpers`
- `prune redundant schema contract tests`
- `focus lookup helper test on negative paths`

这些改动本身不必回滚，但它们解决的问题主要是：

- protocol 内部 contract 表达更单一
- CLI/schema 测试消费路径更短
- helper 和弱重复测试更少

这类工作属于下游收口，不再是当前第一优先的主线推进。

## 主线 / 支线 / 偏线重新标注

### 主线

直接支撑 `claude-code-best` Phase 1 主链的内容：

- `runtime` 中的 turn/query loop、planner routing、worker orchestration
- `session` 中的 event log、resume、snapshot、compaction、replay
- `brains` 中真正影响 planner/runtime 路由的 built-in policy
- resumed confirmation / stop-aware typed signal，只要它仍然影响 resume 与 planning 行为
- tool orchestration 的 execution event、failure、merge、replay

### 支线

为主线提供暴露、验证和文档化的内容：

- `cli` 对 trace / resume / schema 的入口
- `protocol` 对已有 runtime/session/tool contracts 的导出
- README 中对主线能力的说明
- tutorial 对已提交行为变更的解释

### 偏线

当前应暂停继续扩展的内容：

- 仅为了让 `schema bundle` 更“更纯”而继续做 helper/registry/shape 清理
- 仅为了测试更短、更整洁而继续做 protocol 内部去重
- 不改变 runtime 主行为、但持续消耗主线注意力的 protocol-only 清理

## 新的执行顺序

下一阶段按下面顺序推进，不再按最近提交惯性往 `protocol` 深挖。

### 第一优先：找主线行为缺口

围绕 `claude-code-best` 主链继续检查：

- query/turn 主循环是否还有关键行为缺位
- tool orchestration 是否还有未进入事件流的缺口
- resume 后的 query continuation 是否还有不稳定边界
- compaction 是否仍然只落在持久化/兼容层，而没有真正进入行为链

### 第二优先：收紧仍属于主线的 resumed-confirmation / stop-aware 线

继续推进时，只保留那些直接影响 runtime 行为的部分，例如：

- runtime direct-resume vs planner fallback
- planner frontload / stop / append / replace 的 typed 决策
- session replay 是否能无歧义恢复上述行为

如果某项工作只是在 query/aggregate/schema 侧补维度，而不再改行为，应降级。

### 第三优先：把 `protocol/schema` 退回配套层

后续只有两种情况再动它：

- 主线行为新增了新的 first-class contract，需要同步导出
- 主线行为已经落地，但缺少最小必要的 CLI / schema / README 可见性

除此之外，不再主动沿这条线做“纯内聚化清理”。

## 对最近 drift 的处理原则

### 1. 不回滚

最近这段 `protocol/schema` 收口不需要回滚。它们是有效整理，不是错误实现。

### 2. 不继续顺势扩展

问题不在于这些提交必须撤销，而在于继续沿这条线推进，会持续占用主线注意力。

因此从现在开始：

- 暂停新的 protocol-only helper 清理
- 暂停新的 protocol-only 测试瘦身
- 暂停新的 schema contract 纯表达式重构

### 3. 明确标记为“已完成的下游收口”

这段工作应该被视为：

- 已完成的下游整理
- 保留结果
- 不作为当前主线继续扩展

## 下一阶段前 3 个恢复推进主题

### 1. query / turn 主循环与 `resume/continue` 行为边界审计

目标：

- 重新核对 `xagents` 的 coordinator/planner/worker 主链
- 看它是否已经具备 `claude-code-best` 式的 query loop 核心组织
- 明确当前最缺的不是哪个 schema，而是哪个行为节点

### 2. tool orchestration 在 execution event 中的完整性审计

目标：

- 核对工具请求、执行、失败、完成、merge 是否全部进入主链
- 找出仍停留在 helper 层、未进入 replay / trace / session 的部分

### 3. compaction 从“落盘能力”到“行为边界”的差距审计

目标：

- 明确 current compaction 是否仍以 persistence/compatibility 为主
- 明确 runtime/planner/session 还缺哪些真正消费 compact 结果的行为点

## 暂停继续推进的下游清理线

从本次审计起，以下线暂停继续扩展：

- `protocol/schema bundle` 纯 helper 收口
- `protocol` 内部 contract 表达进一步去重
- 不改变 runtime 主行为的 schema-only 测试瘦身

恢复条件只有一个：

- 主线行为变更明确需要新的 first-class visibility

## 使用建议

如果下一轮继续推进，不要再问“`protocol` 还能不能再清一层”。

下一轮更应该问的是：

- `claude-code-best` 的 query/runtime 主链里，`xagents` 还差哪一段行为？
- 现有 resumed-confirmation / stop-aware 线，哪些仍是 runtime 主线，哪些已经退化成分析面？
- compaction 现在到底是行为能力，还是主要还是持久化兼容能力？

这才是当前真正应恢复的主线。
