# 0449: public live session handle

这次补的是首轮 live control 公开化，但只做到 runtime 库内进程内可用的那一层。

前几轮我们已经补到了：

- first-turn live cancel anchor
- live session generation fence
- explicit session identity
- explicit session start collision guard

这些能力让 runtime 内部已经知道：

- 首轮 live run 有稳定的 `session_id`
- 同一个 `session_id` 上的 live ownership 需要按 generation 隔离
- 旧 generation 的 stale finally 不能清掉新 generation

但外部库调用方还缺最后一块公开接口：

- 怎样在 live run 一开始就拿到“这个 session 现在归谁控制”的句柄
- 怎样把“开始执行”和“等待完成”拆开
- 怎样保证旧 handle 不会误 cancel 新 generation

所以这次补的是 public live session handle。

## 1. 这次公开了什么

runtime 现在公开了一等 `LiveSessionHandle`。

它的职责不是“代表整个 session 的所有历史”，而是代表：

- 一个显式 `session_id`
- 当前 live generation 的 ownership
- 这个 generation 上可用的 interrupt / cancel 控制

这点很重要，因为我们现在需要控制的不是抽象 session，而是：

- 这个 session 的哪一轮 live execution
- 这份控制权是不是还属于当前 handle

如果没有 generation ownership，旧 handle 很容易在并发下误伤新 run。

## 2. 为什么 start-live 要立即返回两个句柄

这次 runtime 还公开了 start-live 入口。

它不是老式的“调用一下然后一直等到 session 跑完”，而是拆成两个返回物：

- `LiveSessionHandle`
- spawned completion task / future handle

这样拆开的原因是：

- 调用方可以立刻拿到 live control 句柄
- 同时可以把“等结果”放到另一个异步边界
- 不需要为了能 cancel/interrupt，就自己去猜 runtime 内部 task id

也就是说：

- start-live 负责把 live execution 拉起来，并把控制权公开出去
- completion handle 负责等待最终完成态

这比把一切都塞进单个阻塞入口更接近 `claude-code-best` 这一段主线想要的结构。

## 3. generation-aware interrupt / cancel 解决了什么问题

这次最关键的不是“能 cancel 了”，而是“谁有资格 cancel 当前这一代 live run”。

同一个 `session_id` 可能先后经历多次 live generation。如果控制边界只按 `session_id` 判断，就会出现危险情况：

- 旧 run 留下的 handle 还在
- 新 run 已经开始，拿到了新的 generation
- 旧 handle 再发 cancel
- 结果把新 generation 误杀了

这就是典型的 stale handle 问题。

所以这次 interrupt / cancel 路径必须带 generation ownership：

- handle 只对自己所属 generation 生效
- stale handle 不能 cancel 更新的 generation
- live registry 的读取和释放也要服从这个 ownership fence

这样才能把“公开 live handle”做成可依赖的控制面，而不是新的并发雷区。

## 4. 这次为什么还不做 attach / reconnect

这一步最容易被误写成：

- 既然已经有 public live handle
- 那是不是顺手就该有 attach / reconnect
- CLI 是不是也该加 live control 命令

答案都是否。

因为这次公开的是：

- in-process runtime handle

而 attach / reconnect 要解决的是另一类问题：

- 另一个调用方怎么重新拿回 control ownership
- 当前 live owner 和新 attach 方冲突时怎么算
- 跨进程怎样表达 handle 身份
- CLI/daemon/bridge protocol 要承诺什么稳定接口

这些都不是“顺手把本地 handle 暴露一下”能安全完成的。

所以这次边界必须写死：

- 没有 attach / reconnect
- 没有 live bridge protocol
- 没有新的 CLI live control 命令

新的能力只承诺 runtime library 内部进程内的 live session control。

## 5. 这次测试为什么要盯 stale handle

这次最关键的回归测试不是“cancel 会成功”，而是：

- 旧 generation 的 live handle 不会取消新 generation

因为 public handle 一旦对外开放，最容易出问题的地方就是：

- 旧 handle 被缓存
- finally 顺序乱了
- 新旧 generation 并发交错

如果没有这条测试，文档里说“generation-aware”没有实际约束力。

所以这轮 closeout 的重点不是再扩 CLI，而是先确认 runtime 库边界真的站住：

- public handle 已公开
- completion handle 已拆开
- cancel/interrupt 有 generation fence
- stale handle 不会误伤新 generation

## 6. README 这次为什么要特别写 deferred

README 这次同步写了新的 runtime API，但必须同时明确：

- attach / reconnect 仍然 deferred
- CLI live control 仍然 deferred
- 现在没有 bridge protocol

这是为了防止后续 agent 看到“public live handle”几个字，就误以为：

- CLI 应该已经能接 live handle
- 远端控制应该已经有协议
- attach/reconnect 只是没写文档

都不是。

这次只是把 runtime 主线推进到：

- public in-process live handle

下一阶段如果真要做 attach / reconnect 或 CLI live control，应该作为独立 phase 重新设计。
