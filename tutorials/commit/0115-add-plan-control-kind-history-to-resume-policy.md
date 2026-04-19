## 背景

前几轮我们已经把 `PlanControlKind` 推进到了 trace summary、query、aggregate 和多维 grouped analysis。到这一步，分析面已经足够强，但还有一个明显缺口：

- query 层知道历史上发生过什么
- planner/runtime 却还不一定能直接消费这段 typed control history

尤其在 resumed confirmation 这类弱语义输入上，如果 provenance/source history 不完整，planner 还是可能退回更弱的判断路径。

## 主要目标

把 `PlanControlKind` 的历史真正接回恢复行为层：

1. `SessionMemoryPacket` 持久化 `plan_control_kind_history`
2. `PlannerObservation::ResumedInput` 和 `PlannerContextPacket` 都显式携带这组历史
3. built-in planner 在弱 resumed confirmation 的 fallback 上开始消费这组 history

## 改动概览

- 在 `crates/core/src/lib.rs` 中：
  - 新增 `PlanControlKindHistoryEntry`
  - `SessionMemoryPacket` 新增 `plan_control_kind_history`
  - `PlannerObservation::ResumedInput` 新增 `plan_control_kind_history`
  - `PlannerContextPacket` 新增 `plan_control_kind_history`
  - 顺手把 `PlanControlKind` 补成 `Hash`，方便 runtime 做历史计数
- 在 `crates/runtime/src/lib.rs` 中：
  - session memory 回放时会从 `PlannerDecisionRecorded.decision.control.kind` 累计 `plan_control_kind_history`
  - resumed coordinator observation 和 planner packet 现在都会带出这组历史
  - 补了一条 runtime 测试，锁住 `resume_context -> planner packet` 都能保留 `plan_control_kind_history`
- 在 `crates/brains/src/lib.rs` 中：
  - built-in planner 现在会读取 `plan_control_kind_history`
  - 对弱 resumed confirmation，新增加了一条 fallback：如果 provenance/source history 缺失，但 typed control history 里已经出现过 `ResumedHistoryConfirmationFollowUp` 或对应 low-budget confirmation path，planner 仍能保持正确的 typed continuation
  - 补了一条测试，验证仅靠 `plan_control_kind_history` 也能走到 history-based resumed confirmation 分支
- 在 `README.md` 中：
  - 同步说明 `plan_control_kind_history` 已进入 resume memory 和 planner packet 主路径

## 关键知识

### 1. “可查询”不等于“可决策”

一个字段进入 trace-search，只说明它能被人看见；只有当它进入 runtime/planner 协议，并且真实参与分支判断，它才算进入行为层。

这次提交的重点就是把 `PlanControlKind` 从“分析结果”变成“恢复决策输入”。

### 2. 弱确认词 fallback 最适合吃 typed history

像 `ok`、`好的`、`行` 这种输入，本身信息量极低。如果没有历史信号，planner 很难知道它是在：

- 继续某条已建立的 resumed confirmation 链
- 还是只是一个普通模糊回复

把 `plan_control_kind_history` 接进来后，planner 至少能知道：这个 session 里之前是否真实出现过 `ResumedHistoryConfirmationFollowUp` 之类的 typed control path。这样 fallback 就不再完全依赖字符串级 provenance/source 线索。

## 补充知识

### 1. 枚举要想进 `HashMap`，就得显式 `derive(Hash)`

runtime 这次是按 `PlanControlKind` 做历史计数，所以不能只满足 `Eq`，还必须能作为 `HashMap` 的 key。Rust 里这通常意味着：

```rust
#[derive(Hash)]
```

如果漏掉这个派生，计数逻辑会在编译期直接卡住。

### 2. 协议新增字段时，测试最容易暴露真实接线缺口

这次实际收口过程里，编译器连续指出了：

- core 的 roundtrip packet
- brains 的 planner packet 测试
- runtime 的 resumed observation 测试
- session 的 observation 描述分支

这些都不是“坏事”，反而说明协议字段真的贯穿到了几个关键边界，而不是只在某一个 crate 里悄悄加了个没人用的字段。

## 验证

本次提交执行了：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo fmt
cargo test
```

重点验证：

- `planner_context_packet` 和 resumed observation 的 roundtrip
- `plan_control_kind_history` 的 runtime memory 回放
- planner 基于 `plan_control_kind_history` 的弱 resumed confirmation fallback

## 未覆盖项

- 这次还没有让 runtime 直接根据 `plan_control_kind_history` 改写 control-plane budget 策略
- 也没有把跨 session aggregate 统计结果回流到运行时
- 当前重点是先把 typed control history 变成 resume policy 的正式输入，而不是继续停在 query/analysis 层
