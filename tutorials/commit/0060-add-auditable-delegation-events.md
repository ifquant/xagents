## 背景

前面的实现已经有了这些 delegation 相关事实：

- `TaskStep` 上有 `delegatable`
- core 里有 `DelegationRequest` / `DelegationResult`
- runtime 里对 critic 有一点占位式 delegation 痕迹

但普通 worker queue step 还没有真正进入 delegation 合同。也就是说：

- 你看得见某个 step “可以委托”
- 却看不见 runtime 什么时候真的发起了委托
- replay / trace 里也没有 delegation 的显式节点

## 主要目标

这次提交先不做完整 child session，而是先把 delegation 做成可审计合同：

- `delegatable` 的非 tool step 会真的发出 delegation request
- runtime 会真的落一条 child `Worker` 的 `AgentSpawned`
- 事件流里会出现 `DelegationRequested` / `DelegationCompleted`

## 改动概览

### 1. `ExecutionEvent` 新增 delegation 事件

在 `crates/core/src/lib.rs` 里新增：

- `DelegationRequested`
- `DelegationCompleted`

这样 delegation 不再只是 runtime 内部局部变量，而是进入稳定事件协议。

### 2. runtime 为 delegatable brain step 生成 child worker delegation

在 `crates/runtime/src/lib.rs` 中：

- 新增 `should_delegate_step()`
- 新增 `worker_delegation_request()` / `worker_delegation_result()`

对于 queue 中满足以下条件的 step：

- `delegatable = true`
- 不是 tool path
- profile 允许 worker spawn
- child budget / depth 允许

runtime 现在会：

1. 记录一个 child `Worker` 的 `AgentSpawned`
2. 记录 `DelegationRequested`
3. 执行当前已有的 brain path
4. 在成功/失败/超时后记录 `DelegationCompleted`

注意：这还是“可审计 delegation”，不是独立 child session。

### 3. session trace 现在能看见 delegation

在 `crates/session/src/lib.rs` 中：

- `DelegationRequested`
- `DelegationCompleted`

都被纳入 planning trace 分组和 node summary。

这意味着 `xagents trace` 看到的不再只有：

- plan
- step-start
- execute

还会显式出现 delegation 节点。

## 关键知识

### 1. 先把 delegation 做成“事件合同”，比先做完整 child session 更稳

很多多 agent 系统一上来就做完整 child session、独立 memory、独立生命周期，结果边界一下失控。

更稳的推进顺序通常是：

1. 先把 delegation request/result 协议和审计链补齐
2. 再让 runtime 真正发起可观测的委托
3. 最后才拆成完整 child session 生命周期

这次做的是前两步。

### 2. `delegatable` 只是资格，不是强制 delegation

一个 step 被标记为 `delegatable`，只能说明“可以委托”，不代表 runtime 一定会委托。

真正是否委托，还要看：

- profile 的 worker spawn 策略
- max depth
- child budget

所以 delegation 逻辑必须同时看 step 和 policy。

## 补充知识

### 1. 审计事件比局部变量更适合长期演进

如果 delegation 只存在于某几个函数的局部变量里，后面很难做：

- trace 展示
- replay 对比
- compaction memory
- planner 质量评估

先把它变成事件，是后续演进的基础。

### 2. “child worker 已生成” 和 “独立 child session” 不是一回事

这次的 child worker 仍然只是 runtime 内部的 delegation 形态，不等于：

- 拥有独立 session id
- 拥有独立 event log
- 可以脱离 parent queue 自主运行

这点要分清，否则很容易高估当前 delegation 能力。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test
```

关键新增测试：

- `delegatable_model_step_emits_worker_delegation_events`

它验证一个 `delegatable` 的 model step 确实会产出：

- child `Worker` 的 `AgentSpawned`
- `DelegationRequested`
- `DelegationCompleted`

## 未覆盖项

这次还没有覆盖：

- 真正独立 child session 生命周期
- delegation result 回流成专门 observation 类型
- delegation 与 resume/compaction 的更深耦合
- planner 主动生成显式 `Delegation` step kind
