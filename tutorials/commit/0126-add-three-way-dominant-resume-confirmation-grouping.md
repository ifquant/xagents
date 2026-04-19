## 背景

上一轮已经把 `dominant_resume_confirmation_pattern` 推进到了：

- 单维分组
- `path + dominant_resume_confirmation_pattern`
- `outcome + dominant_resume_confirmation_pattern`

这已经能回答两个常见问题：

- 某种 dominant pattern 通常走哪条 path？
- 某种 dominant pattern 通常落成哪种 outcome？

但还差最后一块闭环：

- 不能直接看“同一条 dominant pattern 在哪条 path 上最终落成什么 outcome”

这意味着分析时仍然要先查 path 组合，再查 outcome 组合，最后自己在脑子里做第二次 join。

## 主要目标

把 dominant resumed-confirmation analytics 补成完整三维分析轴：

1. 新增 `path + outcome + dominant_resume_confirmation_pattern`
2. 让 `trace-search` 直接支持这条 group-by
3. 用 session 测试锁住 grouped key 的语义

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - `PlanningTraceGroupBy` 新增 `PathOutcomeDominantResumeConfirmationPattern`
  - grouped-count 逻辑新增 key：
    - `path:<name>|outcome:<name>|dominant_resume_confirmation_pattern:source:...|control_kind:...`
  - 新增测试：
    - `search_supports_path_outcome_dominant_resume_confirmation_pattern_grouping`
- 在 `crates/cli/src/main.rs` 中：
  - `CliTraceGroupBy` 同步新增对应枚举
  - CLI 到 session 的 group-by 映射接通
- 在 `README.md` 中：
  - 补充说明 dominant pattern 现在已经能直接与 path / outcome 一起形成三维聚合

## 关键知识

### 1. 三维 grouping 的价值，不是“更多维度”，而是少一次脑内拼接

如果只有：

- `path + dominant pattern`
- `outcome + dominant pattern`

那么分析时仍然要做两次观察：

1. dominant pattern 常在哪条 path 上出现
2. dominant pattern 常落成什么 outcome

但这两者并不等价于：

- 某个 dominant pattern 在某条具体 path 上，最终落成某个具体 outcome

三维 group-by 的意义就是把这条真正的问题一次性表达出来。

### 2. dominant pattern 仍然必须保留完整结构

这里没有把 dominant pattern 简化成单个 source，而是继续保留：

- `source`
- `control_kind`

原因很直接：

- `HistoryBased` 和 `LowBudget` 只是恢复确认的来源面
- `control_kind` 才决定它究竟走的是哪类 typed control path

如果只保留 source，三维 grouping 看起来更短，但会把真正的控制语义压平。

## 补充知识

### 1. 为什么这次补的是 `path + outcome + dominant pattern`，而不是别的三维组合

当前 dominant pattern 已经有：

- 单维
- path 二维
- outcome 二维

所以最自然的下一刀，不是再堆别的旁支，而是把这组分析轴闭环成完整三维。这比重新开新方向更稳，也更符合“继续”语境下的相邻推进。

### 2. grouped key 的顺序也属于协议的一部分

这里明确把 key 固定成：

1. `path`
2. `outcome`
3. `dominant_resume_confirmation_pattern`

不是随便排。原因是：

- `path -> outcome` 是执行过程更自然的阅读顺序
- dominant pattern 放在最后，更像“这条执行结果对应的主解释模式”

一旦顺序固定，后续 CLI、aggregate 对比和人工排查都会更稳定。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

重点验证：

- 三维 dominant pattern grouped key 生成正确
- CLI 的新 group-by 变体可编译并正确映射
- 现有 dominant pattern 与 confirmation analytics 测试未回归

## 未覆盖项

- 这次还没有把 dominant pattern 进一步回流成新的 runtime / planner 自适应策略
- 也没有增加新的 dominant pattern sort 维度
- 当前目标只是把 dominant resumed-confirmation analytics 从二维推进到完整三维分析轴
