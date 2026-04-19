# 背景

上一轮 runtime 已经新增了一个更细的恢复来源：

- `HistoryBasedStatusFollowUpConfirmation`

它表示：

- 这次 direct resume 不是因为“当前只剩最后一轮 planner budget”
- 而是因为 session 已经证明过一次 `status-check -> confirmation -> direct resume` 的交互链成立

这样做对 runtime 是对的，但如果外层 query / CLI 还不认识这个 provenance，就会有一个明显缺口：

- 行为已经存在
- trace detail 里也会写出来
- 但筛选、查询和 CLI 参数层还没把它当成正式选项

这一步就是把这个新 provenance 补成 query/CLI 的一等公民。

# 主要目标

1. 让 CLI 的 `--resume-provenance` 能接受 `HistoryBasedStatusFollowUpConfirmation`
2. 补一条 session query 测试，确保它能按这个新 provenance 过滤
3. 同步 README，让外层用法和 runtime 语义一致

# 改动概览

涉及文件：

- `/Users/dev/workspace2/agents_research/xagents/crates/cli/src/main.rs`
- `/Users/dev/workspace2/agents_research/xagents/crates/session/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/README.md`

主要变化：

- `CliResumeProvenance` 新增 `HistoryBasedStatusFollowUpConfirmation`
- `impl From<CliResumeProvenance> for ResumeProvenance` 同步支持新分支
- `session_trace_query_filters_by_resume_provenance` 测试现在覆盖三类 resume provenance：
  - `ExplicitContinue`
  - `LowBudgetStatusFollowUpConfirmation`
  - `HistoryBasedStatusFollowUpConfirmation`

# 关键知识

## 1. 新 runtime provenance 如果不接到 CLI 层，就很容易变成“只有代码知道的内部状态”

很多控制路径改动一开始只在 runtime 生效，但如果：

- CLI 不能选
- query 不能测
- README 不写

后续别人就很难把这条行为真正用起来。  
所以一旦 provenance 已经进入协议，CLI 参数通常也要尽快补齐。

## 2. query 测试最好显式覆盖每个 provenance 变体

`ResumeProvenance` 是 enum。  
理论上只要字段比较逻辑没错，新变体也应该自动能工作。  
但显式补一条测试仍然有价值，因为它能防住这些常见问题：

- CLI enum 忘记同步
- 未来手写转换漏分支
- README 和测试样例继续只覆盖旧值

# 补充知识

## 补充 1：接口补齐和功能本体一样重要

很多时候代码里“已经支持”不等于用户“已经能用”。  
像这种 provenance/filter 入口，看起来只是小外围，但它决定了：

- 你能不能直接搜出这种行为
- 你能不能量化它的命中率
- 后续能不能围绕它继续调 policy

## 补充 2：枚举类型最容易在“外层映射”这里掉同步

Rust 内部的 enum 改了，编译器通常会帮你发现大部分漏改。  
但一旦走到：

- `clap::ValueEnum`
- 手写 `From` 转换
- 文档里的参数说明

这些边界，就很容易出现“内部支持了，外部还没开放”的情况。  
所以每次新增对外可见的 enum 变体时，最好顺手查一遍 CLI 映射层。

# 验证

本次使用了这些验证：

```bash
cargo test -p xagents-session --lib session_trace_query_filters_by_resume_provenance -- --nocapture
cargo fmt
cargo test
```

# 未覆盖项

这次还没有继续做：

- 还没有新增专门按 `HistoryBasedStatusFollowUpConfirmation` 聚合统计的独立 query 维度
- 还没有给 CLI 增加更短的 provenance 别名
- 还没有把这条 provenance 单独做成 summary 里的快捷字段
