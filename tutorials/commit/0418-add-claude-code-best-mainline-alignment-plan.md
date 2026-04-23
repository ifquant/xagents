# 0418: 把主线重审继续落成可执行的 `claude-code-best` 对齐计划

上一提交已经回答了一个关键问题：

- 最近这段 `protocol/schema` 收口是不是已经偏离 `xagents` 当前真正的主线？

答案是：有偏离风险。

但只有“知道偏了”还不够。下一步真正需要的是：

- 不再停留在结论层
- 把“回到 `claude-code-best` 主线”写成后续实现和并发拆分都能直接使用的执行计划

这次提交做的就是这件事。

## 1. 为什么上一份文档还不够

`0417` 那篇文档已经写清楚：

- 什么是主线
- 什么是支线
- 最近哪条线明显 drift
- 为什么 `protocol/schema` 不该继续当第一优先

但它仍然更像一份审计结论，而不是实现起点。

如果没有下一份更落地的文档，后面继续推进时还是容易发生两种问题：

### 问题 1：知道该回主线，但不知道先从哪一包下手

比如：

- 是先审 query loop？
- 还是先补 tool orchestration？
- 还是先做 compaction？

如果这些没有被排成顺序，继续推进时还是可能又被最近的局部惯性带偏。

### 问题 2：知道 `protocol` 应该降级，但不知道“什么时候又可以动它”

如果只写“先别深挖 `protocol`”，后续很容易又出现：

- 为了让 schema 更纯，再清一层 helper
- 为了让测试更短，再删一轮 wrapper

结果主线注意力又被拉走。

所以这次新增的文档，重点不是再证明 drift，而是把：

- 主线执行顺序
- 三个主包
- `protocol/schema` 的冻结规则

都写死。

## 2. 这次新增了什么

新增文档：

- `notes/claude-code-best-mainline-alignment-plan.md`

它比上一份审计文档更进一步，明确写了：

### 1. 仓内主链现状

不是抽象讨论，而是直接把仓里的现状落到：

- `core`
- `runtime`
- `session`
- `brains`

这些层上。

例如这次明确确认了：

- `ToolCall` / `ToolResult` / `ExecutionEvent` 已经是现有主链的一部分
- `resume(...)`、`resume_context`、`latest_compaction` 已经不是附加能力
- `CompactionHook` 已经存在，但“是否真正进入行为边界”仍未收口

这很重要，因为它避免以后再用“感觉上好像还没做”来驱动错误优先级。

### 2. 三个固定主包

这次把下一阶段固定成三包：

1. Query / turn 主循环对齐审计
2. Tool orchestration 事件流完整性审计
3. Compaction 行为边界差距审计

这意味着以后“继续推进”时，不应该再直接从文件或最近 commit 惯性出发，而是先问：

- 这次属于哪一包？

### 3. `protocol/schema` 的冻结规则

这次不是模糊地说“先别弄 protocol”，而是明确给出允许再动它的前提：

1. 主线行为新增了新的 first-class contract
2. 主线行为已经落地，但缺少最小必要的 CLI/schema/README 暴露

除此之外：

- protocol-only helper 清理
- protocol-only 表达式重构
- protocol-only 测试瘦身

都暂停。

这条规则本身就是为了防止再次 drift。

## 3. 为什么这次把 Query / Tool / Compaction 分成三包

因为这三包对应的不是平均拆分，而是真正的主线关系。

### 包 1：Query / Turn 主循环

这是最中心的一包。

如果 query loop 的边界没有重新收紧，后面的：

- resumed confirmation
- tool orchestration
- compaction

就都容易继续长在局部 heuristic 上，而不是统一 runtime 主链上。

所以它必须第一优先。

### 包 2：Tool orchestration

`claude-code-best` 给 `xagents` 的一个核心启发，就是：

- 工具调用必须进入主链
- 不能只是普通 helper 函数组装

仓里现在已经有大量 tool 事件，但还没正式审计哪些已经完整进入主链，哪些只是在局部路径成立。

所以它必须第二优先。

### 包 3：Compaction 行为边界

这是最容易“看起来做了很多，实际上主线还没收口”的一包。

因为仓里已经有：

- compaction 文件
- compaction 恢复
- memory packet
- 兼容性测试

但这些都不自动等于：

- compaction 已经真正进入 query/runtime 行为边界

所以这一包必须作为第三优先，专门审。

## 4. 这次为什么没有继续扩文档到 README

因为这次文档的目标是：

- 给后续实现轮和并发拆分用

而不是给最终用户解释产品能力。

所以优先放在：

- `notes/`

而不是继续往：

- `README`

里塞更多主线排序说明。

README 仍然更适合写：

- 当前已有能力
- 当前参考优先级
- 使用方式

而这次文档更像：

- 内部执行准则
- 下一轮实现的路线固定器

## 5. 这次提交没有做什么

这次没有改：

- `runtime`
- `session`
- `brains`
- `core`
- `protocol`
- `cli`

也没有再去触碰：

- 最近那串 `protocol` 收口提交

因为这次的目标是把执行顺序写清楚，而不是已经开始下一轮行为实现。

## 6. 验证

这次还是文档型提交，验证保持最小：

```bash
git -C /Users/dev/workspace2/agents_research/xagents status --short --branch
cargo fmt --check
```

另外，这次文档内容本身直接基于仓内现有代码定位与主线审计文档整理，没有扩成新的代码行为检查。

## 7. 一个后续使用规则

从这次开始，后面如果再说“继续推进”，最好先看三件事：

### 1. 这次属于哪一包

- query / turn loop
- tool orchestration
- compaction / resume 行为边界

### 2. 这次改变的是 runtime 行为，还是只是可见性

如果只是：

- schema
- CLI 输出
- query 维度
- aggregate/group-by

那默认它不是第一优先。

### 3. 为什么不是 protocol-only 清理

如果回答不了这个问题，就说明这次大概率不该先做。

这就是这次文档真正想固定下来的主线纪律。
