# 0046: 把 critic review 也接回 coordinator

这次改动的目标，不是让 `critic` 变聪明，而是先把它从“写一句审查文本就结束”的死胡同里拉出来，变成 runtime 里一个真正可继续编排的控制节点。

对应提交主题：

- `Core: add critic review replanning observation`

## 这次为什么要做

前几步我们已经把这些分支收进了统一的 `observe -> replan` 闭环：

- 成功结果
- failure
- review request
- permission deny
- timeout

但 `critic` 自己其实还是半成品。

之前的行为是：

1. coordinator 决定要不要走 critic
2. critic 写出一段自由文本，比如 `critic review: ...`
3. 文本被 merge 到事件流
4. 流程通常就在这里停住

这有两个问题：

- runtime 看得到“进入了 critic”，但看不到“critic 的结果是什么结构”
- 后续如果要做真正的 Claude Code 风格审查闭环，就没有稳定协议可以接下一步动作

所以这一步要补的是：

- 把 critic 的输出收成 typed observation
- 再交回 coordinator 决定后续要不要继续

## 新增了什么类型

在 `crates/core/src/lib.rs` 里新增了：

```rust
pub struct CriticReviewObservation {
    pub originating_request: String,
    pub critique: String,
}
```

这个结构的意义很直接：

- `originating_request` 表示这次审查针对的原始执行请求
- `critique` 表示 critic 产出的审查内容

这样 session replay、planner、后续 bridge 都不需要再靠自由文本猜上下文。

## runtime 现在怎么走

在 `crates/runtime/src/lib.rs` 里，`PlannedTurn::Critic` 执行完以后不再只是写一条 message 然后结束，而是会额外创建：

- `CoordinatorObservation::CriticReviewCompleted`

然后把这个 observation 再交回 `plan_next_turn(...)`。

也就是说流程从：

`failure -> critic -> stop`

变成了：

`failure -> critic -> critic review observation -> coordinator -> optional next step`

## 为什么默认不自动继续

这里要非常克制。

如果 built-in planner 一看到 `CriticReviewObservation` 就默认回一个新的 `model` follow-up，那么系统会变成：

- 失败
- critic 审查
- 再自动走一个 model turn

这会把原本稳定的“审查后结束”默认行为改坏，而且很容易产生无意义自旋。

所以这一步的默认策略是：

- planner **理解** `CriticReviewObservation`
- 但默认把它映射回原始请求，表示“我记录了这次审查，但没有新动作”

runtime 看到“路由结果等于原始请求”时，就不会继续派发下一步。

只有两种情况会继续：

- 自定义 planner router 显式给出一个新 instruction
- 后面接入真实 model planner，并且它明确返回不同于原请求的下一步

这就是“先把协议打通，但不擅自扩大默认行为”的做法。

## 这次测试覆盖了什么

这次补了三层测试：

1. `core` round-trip

- `CriticReviewObservation` 可以正常序列化 / 反序列化

2. `brains` planner 识别

- built-in planner 能识别结构化 critic observation
- 默认返回 `Model` 路径，并把 instruction 设回原始请求

3. `runtime` 集成链路

- 普通默认 runtime 下，原来的 `critic_can_review_failed_execution` 仍然保持“critic review”收尾，不会被意外改成自动继续
- 自定义 `ReplanningTestRouter` 时，critic observation 可以触发新的恢复动作，完整跑通：

`tool failure -> critic review -> coordinator replan -> recovery tool`

## 一个真实的工程判断

这一步看起来只是“多加了一个 struct”，但其实解决的是行为边界问题：

- 如果你先让 critic 自动继续，但没有结构化协议，后面会很难审计
- 如果你先有结构化协议，再保守决定默认是否继续，后面接真实模型会稳得多

在 agent runtime 里，**先把中间状态显式化，通常比先追求“更自动”更重要**。

## 两个入门补充知识

### 1. “理解一种输入”不等于“必须继续执行”

planner 能 parse 一个 observation，只说明它知道这是什么。

接下来有三种不同层次的行为：

- 识别它
- 记录它
- 基于它派发新动作

这三件事最好分开设计，不要绑死。

### 2. 做 runtime 演进时，默认行为要比扩展能力更重要

如果一个改动让系统“理论上更强”，但顺手破坏了原来的稳定收尾路径，那通常不是好改动。

runtime 的演进顺序更合理的是：

1. 先补稳定协议
2. 再补可选能力
3. 最后才放开默认自动化

## 这次怎么验证

执行：

```bash
cargo fmt
cargo test
```

都通过后，再提交这个 feature slice。
