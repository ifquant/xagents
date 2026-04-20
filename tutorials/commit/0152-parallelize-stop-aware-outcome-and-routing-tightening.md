# 0152: 并行收口 stop-aware outcome 分组与 repeated-stop 路由

这一提交是一次真正的并行 slice：不是只沿单一文件往前推，而是把 stop-aware 主线拆成三条互不抢写的线同时收口，然后再合回主分支。

这一轮的三条线分别是：

1. `session/cli`
   - 给 stop-aware outcome 补最小 query/group-by 入口
2. `runtime`
   - 收紧 repeated-stop dominant 链上的 direct-resume shortcut
3. `brains`
   - 让 repeated-stop wrap-up / finish 路由直接信 dominant stop reason

## 为什么这轮值得并行

到上一轮为止，我们已经有：

- typed `resume_stop_reason`
- typed `dominant_resume_stop_reason`
- typed stop-aware trace outcome
- dedicated aggregate stats

但还差两类缺口：

1. query 侧没有一条最小的 dedicated group-by
2. behavior 侧对 repeated-stop 仍然部分依赖 `resumed_append_state == Multiple`

这两类缺口可以并行做，因为写面天然分开：

- query 在 `session/cli`
- direct-resume 在 `runtime`
- planner frontload 在 `brains`

## 1. `session/cli`：新增 `stop-aware-outcome` group-by

这一轮没有继续扩新的 path/outcome 组合，而是只补了一条最小一等维度：

```text
--group-by stop-aware-outcome
```

对应 key 只有三种：

- `stop_aware_outcome:history-based-clean-stop`
- `stop_aware_outcome:repeated-continuation-preserving-stop`
- `stop_aware_outcome:unknown`

这里刻意不继续补：

- `path + stop-aware-outcome`
- `outcome + stop-aware-outcome`

因为那样又会回到无休止的笛卡尔积扩张。

## 2. `runtime`：repeated-stop dominant 不再放行强 continuation shortcut

以前 repeated-stop 的强 continuation confirmation 是否还能 direct resume，还部分依赖 append state。

这轮把它收得更硬：

- 如果 `dominant_resume_stop_reason == RepeatedContinuationPreservingConfirmation`
- 那么像 `go ahead` 这种强 continuation confirmation
- 也不会再 direct resume，而会先回 planner

history-based stop 则保留更宽松的行为，不被这轮一起收紧。

所以这次不是“全局更保守”，而是只让 repeated-stop 这条链更像真正的 stop-aware chain。

## 3. `brains`：wrap-up / finish 路由直接信 dominant stop reason

planner 这一侧也同步把 repeated-stop 的 wrap-up 路由从：

- “dominant repeated stop + multiple append”

收成了：

- “dominant repeated stop”

也就是说，只要 dominant signal 已经足够明确，就直接 frontload stop-aware finish artifact，不再要求 source/control history 或 append state 再补一轮证据。

同时 repeated-stop 的 follow-up goal 也更明确了：

```text
stop without extending the queue after repeated continuation-preserving confirms
```

这句比之前的“stop after repeated…”更准确，因为它把真正的 policy intent 说清楚了：

- 不是普通 stop
- 而是“不要再把 queue 继续接长”

## 并行合并时我关心什么

并行不是目标，边界清楚才是目标。

这轮能安全并行，是因为：

- `session/cli` 不碰 `runtime/brains`
- `runtime` 不碰 `session/brains`
- `brains` 不碰 `runtime/session`

主线程只做：

- patch 回收
- README 同步
- 教程落盘
- 统一验证

这才是真正可复用的并行拆分方式。

## 验证

这一轮合并后的验证是：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 这一提交的边界

包含：

- `stop-aware-outcome` 单维 group-by
- repeated-stop dominant 的 runtime shortcut 收紧
- repeated-stop finish/wrap-up 的 planner route 收紧
- README 和教程同步

不包含：

- 新的 core protocol 字段
- 新的复合 group-by 笛卡尔积
- history-based stop 的额外收紧

所以这一刀是“并行收口现有 typed signal”，不是再开新协议面。
