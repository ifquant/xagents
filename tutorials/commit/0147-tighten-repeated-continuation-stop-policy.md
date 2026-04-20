# 0147: 收紧 repeated continuation-preserving stop 链的 continuation 路由

这一篇记录的是下一小段 stop-aware policy slice：`multiple` append 已经不只是“可以收口”的信号，而是把 repeated continuation-preserving stop 链收紧到比 history-based stop 链更严格的级别。

## 这次要说明什么

前一阶段我们已经把恢复确认分成了几类可读信号：

- `HistoryBasedConfirmation`
- `RepeatedContinuationPreservingConfirmation`
- `resumed_append_state = multiple`

到这一步，关键不再是“能不能识别出来”，而是“识别出来以后怎么路由”。

这次文档要强调的是：

- `multiple` append 的 repeated continuation-preserving 链，优先级已经高到要先回 planner
- 这条链不能再把 continuation confirmation 当成直接续跑的许可
- 即便看起来是比较强的 continuation confirmation，也应该先走 stop-aware follow-up

这比 history-based stop 链更严格。

## 为什么要这样收紧

history-based stop 链的核心问题，是历史已经表明“这里该停一下，再确认下一步”。

repeated continuation-preserving stop 链的问题更进一步：

- 它已经证明自己会反复把 continuation 接长
- 如果还允许强确认词直接穿过去，active queue 会继续膨胀
- 这时最稳妥的做法不是“再信一次 continuation”，而是把决定权交回 planner，让 stop/finish 语义先落地

所以这条 policy slice 的重点不是扩大能力，而是收口。

## 这次怎么记

这篇教程只保留一个核心结论：

> `multiple` append 的 repeated continuation-preserving stop 链，比 history-based stop 链更严格；它会把 continuation confirmation 先送回 planner/stop-aware follow-up，而不是直接 continuation。

这样后续再看 README、trace summary 或 query 结果时，就不会把两类 stop 链混成同一种行为假设。

## 一个小知识点

做这种 policy slice 文档时，最好把“识别维度”和“路由维度”分开写。

- 识别维度回答的是“这条链属于哪一类 stop provenance”
- 路由维度回答的是“这类链下一步应该 direct continuation，还是先回 planner”

如果这两层混在一起，后面很容易在 README 里写出自相矛盾的规则。
