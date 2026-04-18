# 0077: 在低 planner budget 下前置 control observation 的恢复步骤

这次提交继续沿着 Claude Code 主线，把上一轮的 low-budget queue 策略从普通请求扩到了 control observations。

一句话说，就是：

- 之前：低 planner budget 时，普通 `search/fs/knowledge/action` 请求会前置一个收尾 `Model` step
- 现在：`failure/review/timeout/permission denied/delegation(no merge directive)` 这些控制分支，也会在最后一轮 planning budget 下被前置成显式两步 queue

## 为什么要做

上一轮已经有了一个明确方向：

- 如果只剩最后一轮 planner budget
- 就不要再把“后面再说”的事情押给下一轮 replan

所以 built-in planner 已经会把：

- 显式执行 step
- 后续整理结果的 `Model` step

一起打包进同一个 `PlanningArtifact.queue`。

但那时只覆盖了“正常请求”：

- `search for ...`
- `read ...`
- `look up ...`
- `run action ...`

真正接近 Claude Code 的系统，不能只在顺风路径上做这件事。  
在真实使用里，更容易吃掉最后几轮 planner budget 的，往往恰恰是控制分支：

- 工具失败了
- 被拒绝了
- 超时了
- critic 提了 review
- delegation 回来了但没有明确 merge directive

如果这些分支仍然只返回一个“模糊的 model follow-up”，那最后几轮 budget 下的恢复行为还是会偏脆。

所以这次的目标是把 low-budget frontloading 从正常路径扩到控制路径。

## 这次改了什么

### 1. `should_frontload_follow_up` 不再只限于 `InitialInput/ResumedInput`

文件：

- `crates/brains/src/lib.rs`

一开始我把前置策略限制成：

- 只有 `InitialInput`
- 或者 `ResumedInput`

才允许根据 `remaining_planner_rounds` 前置更多步骤。

这对普通请求没问题，但控制观察输入根本进不来。

这次改成更直接的条件：

- 只要当前 packet 存在
- 且 `remaining_planner_rounds <= 1`

就允许 built-in planner 进入 frontload 分支。

这看起来只是个 if 条件变化，但语义很关键。  
它意味着：

- “low-budget 策略”不再是普通请求专属能力
- 而是 planner 的通用收束策略

### 2. 为 control observations 单独加了 frontload helper

新增 helper：

- `serialize_frontloaded_control_follow_up_artifact(...)`

它会生成一个两步 `Model` queue：

1. 第一步：把完整 control observation packet 直接作为 `Model` step 输入
2. 第二步：一个 plain-text 的收尾 `Model` step

比如在 `permission denied` 场景下，会生成：

1. 原始 packet JSON
2. `finish the control-path recovery for request \`...\``

这样做的用意是把控制路径拆成两个明确阶段：

1. 先理解当前控制面输入
2. 再基于它收束任务

这比只给一个 `instruction=None` 的松散 `PlanDecision` 更稳定，因为 queue 已经把恢复与收尾都固定下来了。

### 3. 这次覆盖了哪些 control observations

当前 low-budget frontload 已覆盖：

- `ToolFailureObservation`
- `ReviewObservation`
- `PermissionDeniedObservation`
- `TimeoutObservation`
- `CriticReviewObservation`
- `DelegationObservation`

其中 delegation 有一个边界：

- 如果已有显式 `merge_directive`
  还是优先走原本更强的结构化 merge path
- 只有“没有 merge directive，但又需要 model merge”的 delegation result
  才会进入新的 low-budget control frontload

这很重要，因为它保证这次不是把更强的 typed continuation contract 回退掉，而只是给“还没被强结构化接住的控制分支”补一个更稳的低预算收束策略。

### 4. 为什么第一步直接用 packet JSON，而不是转成自然语言摘要

因为当前 runtime 已经把：

- `PlannerObservation`
- `PlannerContextPacket`
- `control_plane_budget`

都做成了强类型协议。

既然 packet 本身已经是系统内部的正式语义载体，那在 control recovery 的第一步里，直接把它交给 `Model` step，反而比再临时转一遍自由文本更稳定。

这样至少能保证：

- observation kind 不丢
- originating request 不丢
- 剩余 control-plane budget 不丢

也就是“恢复输入”继续沿用 runtime 真实协议，而不是又退回 prompt 工程猜测。

## 这次加的测试

### `brains` 层

新增：

- `planner_route_frontloads_permission_denied_follow_up_when_budget_is_low`

这个测试验证了：

- 当 packet 是 `PermissionDenied`
- 且 `remaining_planner_rounds == 1`

built-in planner 确实会给出：

- 两条 `Model` steps
- `frontloaded=true`

而不是继续走原来的单步 `control-follow-up`

这能证明 control observation 已经真的吃到 low-budget 策略，不只是 README 说说而已。

## 这次刻意没做什么

有一件事我刻意没有在本次提交里继续追下去：

- 不把 runtime 里每一条 control observation 路径都立刻补成新的集成测试

原因是我在追一条 runtime 集成测时确认了一个现状：

- `route_request_with_policy(...)` 目前会先消耗 planner round
- 然后才知道这轮 routing 是否真的产出了 artifact

所以对于某些“初始 explicit-prefix 请求 -> 后续 control observation”链路，  
前面那个“没产出 artifact 的 planner probe”也会先吃掉一轮 budget。

这会影响某些 control-path 集成测试的预算设定，但它本身又是另一个值得单独处理的 runtime 语义问题。  
如果这次继续往下追，就会把当前提交从“扩 low-budget 策略”做散成“顺手重写 planner round accounting”。

所以本轮先停在这里：

- 先让 built-in planner 的控制路径 low-budget 策略稳定
- 后面再单独处理 runtime 的 planner round 计费语义

这才符合小步推进和高信息量提交的原则。

## 验证方式

这次实际跑过：

```bash
cargo fmt
cargo test -p xagents-brains --lib planner_route_frontloads_permission_denied_follow_up_when_budget_is_low
cargo test
```

## 给新手的两个补充知识点

### 1. 先把策略做对，再决定计费语义是否要跟着收紧

系统里经常会有两类问题缠在一起：

- 决策策略不够稳
- 计费/预算统计不够准

如果一次同时改两者，提交会很难审，也很难验证。

这次的做法是：

- 先把 low-budget control recovery 的策略补齐
- 暂时不顺手重写 planner round accounting

这样每次提交都还有清晰主题。

### 2. control path 最怕“只给模糊 follow-up，不给显式 queue”

普通 happy path 里，一个模糊的 model follow-up 可能还能凑合。  
但在失败、拒绝、超时这些控制分支里，如果还是只给一个模糊 follow-up，后面往往更容易继续发散。

把恢复动作和收尾动作写成显式 queue，最大的好处不是“更复杂”，而是：

- runtime 能稳定继续
- trace 能稳定回放
- budget 不够时也不容易半路掉线
