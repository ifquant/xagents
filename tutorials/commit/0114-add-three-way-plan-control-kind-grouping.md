## 背景

前两轮已经把 `PlanControlKind` 推进到了：

- 单维分组
- `path + plan_control_kind`
- `outcome + plan_control_kind`

这已经能回答不少问题，但还不够完整。真正做 trace 诊断时，经常想直接看到一条三维组合：

- 这个 `path`
- 产生了这个 `outcome`
- 对应的是这个 `plan_control_kind`

如果缺这层，分析时还是得人工把两个复合分组结果再拼一次。

## 主要目标

把 `PlanControlKind` 推进到三维 grouped analysis，新增：

- `path + outcome + plan_control_kind`

让 `trace-search` 可以直接输出完整组合的 grouped key。

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - 给 `PlanningTraceGroupBy` 新增 `PathOutcomePlanControlKind`
  - grouped key 生成逻辑新增：
    `path:<name>|outcome:<name>|plan_control_kind:<name>`
  - 补了一条跨 session 测试，验证三维组合 grouped key 能正确统计
- 在 `crates/cli/src/main.rs` 中：
  - `CliTraceGroupBy` 新增 `PathOutcomePlanControlKind`
  - CLI 支持 `--group-by path-outcome-plan-control-kind`
- 在 `README.md` 中：
  - 更新 `--group-by` 支持列表
  - 增加三维 grouped key 示例

## 关键知识

### 1. 三维分组解决的是“上下文完整性”

单维和二维分组都在压缩信息：

- 单维：只知道 control kind 的数量
- 二维：知道它和 path 或 outcome 的关联

三维分组则能一次性保留：

- 执行路径
- 结果类型
- 控制语义

这样你看到一个 grouped key，就已经拿到了足够完整的诊断上下文。

### 2. grouped key 的顺序本身就是协议

这里没有随意换成别的排列顺序，而是固定成：

`path -> outcome -> plan_control_kind`

原因很简单：

1. `path` 是执行大类
2. `outcome` 是结果
3. `plan_control_kind` 是控制语义

这个顺序更接近“先发生什么，再得到什么，再用什么控制逻辑处理”的阅读习惯。对 CLI 输出和后续日志检索都更稳定。

## 补充知识

### 1. 测试三维分组时，最好直接用真实 trace summary 来源

这次测试没有伪造 grouped key，而是继续走：

- `PlannerDecisionRecorded`
- `MessageMerged`
- `ToolCallFailed`

这样 summary 里的 `path`、`outcome`、`plan_control_kind` 都来自真实回放路径，能验证三维分组是协议层真的通了，而不是只验证字符串拼接。

### 2. CLI 分组枚举一旦增长，README 也必须同步

`trace-search` 这类工具的价值很大程度上取决于“用户知道它能查什么”。所以每次扩 group-by 维度，都要同步 README 和 tutorial；否则功能虽然在代码里存在，但对后来的协作者来说等于不存在。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test
```

重点验证了 `search_supports_three_way_plan_control_kind_grouping`，确保三维 grouped key 会正确进入 aggregate 结果。

## 未覆盖项

- 这次还没有继续扩展到更高维的组合
- 也没有把三维 grouped signal 进一步接进 runtime policy 或 control-plane budget 策略
- 当前重点是先把 trace-search 的分析表达力补到一个更完整的诊断层级
