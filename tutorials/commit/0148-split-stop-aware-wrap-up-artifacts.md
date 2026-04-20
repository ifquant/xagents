# 0148: 把 stop-aware `wrap up` 请求拆成两类 finish artifact

这一提交继续沿 resumed confirmation / stop-pattern 主线往前推，但收的不是新的 query 维度，而是一个行为层缺口：

- `wrap up`
- `finish it`
- `收尾`

这类显式收尾请求，之前还可能被 runtime 当成普通 low-budget preplanned wrap-up 直接续跑。这样一来，planner 就没有机会根据 stop provenance 产出真正分化的 finish artifact。

## 这次解决的问题

前面几轮已经把两类 stop-aware resumed chain 区分清楚了：

- `HistoryBasedConfirmation`
- `RepeatedContinuationPreservingConfirmation`

而且强 / 弱 continuation confirmation 也已经开始分化：

- repeated continuation-preserving stop 链更严格
- history-based stop 链更宽一点

但这里还留着一个洞：

- 用户不一定会说 `ok` 或 `go ahead`
- 也可能直接说 `finish it` / `wrap up` / `收尾`

如果这类请求还走普通 preplanned wrap-up 直通，那么 stop-aware policy 就只覆盖了“确认式续跑”，没有覆盖“显式收尾”。

这会让同一条 resumed chain 在两种相近意图下走出两套不同语义：

- continuation confirmation 走 stop-aware planner
- wrap-up request 却直接 resume queue

这不稳。

## 这次怎么收

### 1. runtime 不再让 stop-aware wrap-up 直通

`runtime` 里原本有一条低预算捷径：

- preplanned queue
- planner budget 很低
- 用户说 `finish it` / `wrap up`

就直接从 session memory 恢复 queue。

现在这条捷径多了一个前提：

- 只有 **没有** `dominant_resume_stop_reason` 时，才允许继续走普通 low-budget preplanned wrap-up

也就是说，只要 resumed chain 已经明确进入 stop-aware 语义，显式 `wrap up` 就要重新回到 planner。

### 2. planner 把 stop-aware wrap-up 拆成两类 artifact

这次真正新增的是两条显式 finish artifact：

- history-based stop:
  - `finish the resumed confirmation flow and stop cleanly after history-based confirmation`
- repeated continuation-preserving stop:
  - `finish the resumed confirmation flow and stop after repeated continuation-preserving confirms`

两者都走 `Stop`，但 follow-up goal 不再共用同一段宽泛文案。

这很重要，因为之后看 trace、memory reconstruction 或 policy 行为时，已经可以直接看出：

- 这是“基于历史确认后干净收尾”
- 还是“因为 continuation-preserving confirm 已经重复太多次，所以强制收口”

## 这次的实际策略变化

可以把它理解成一句话：

> stop-aware resumed chain 的 `wrap up` 请求，不再是普通“把队列跑完”，而是“先按 stop provenance 决定怎么收尾”。

所以这次不是让系统“更能做事”，而是让它“更不容易在错误语义下把事做完”。

## 为什么这一步值得单独做

如果没有这一步，前面的 policy 分化会停在很窄的一层：

- 只覆盖 continuation confirmation
- 不覆盖 explicit finish intent

那用户只要换一种说法，系统就可能绕开已经建立好的 stop-aware control-plane。

这会让同一条 resumed chain 的行为变得不稳定，也让后续分析难以解释。

## 验证

这轮对应的验证包括：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test -p xagents-brains --lib
```

集成收口还要继续跑：

```bash
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 一个小知识点

在 control-plane 里，`continue` 和 `finish` 不是一回事。

- `continue` 关注的是“还能不能沿当前链继续走”
- `finish` 关注的是“应该以什么语义收尾”

如果系统只把 `continue` 做成 typed policy，而把 `finish` 留给普通 queue resume，最后还是会在显式收尾请求上漏掉一块关键行为。
