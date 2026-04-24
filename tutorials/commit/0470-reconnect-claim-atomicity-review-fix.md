## 背景

`0469` 已经把 reconnect ownership claim 做成了 runtime-only 的 claimant lease，但后续 review 指出一个更细的原子性问题：`attach_reconnect_session(...)` 先看到 `Attachable`，再 mint claim，而 claim 阶段没有重新确认当前 live generation 还是不是同一个可附着边界。

这会留下一个小窗口：如果 session 在 admission 和 claim 之间切到新 generation、进入 terminalizing、或被取消，API 仍可能对旧 generation 返回成功。

## 主要目标

这次 review fix 只做两件事：

- claim 阶段重验当前 live registry 里的 generation / task / state
- 补一条 stale handle 直测，锁住 admission-to-claim 之间的状态变化

## 改动概览

- `claim_reconnect_ownership(...)` 现在会先看当前 live session registry
- 如果 generation、task_id、cancelled、terminalizing 任一不匹配，就不再继续 mint claim，而是返回 `RequiresReinspection`
- `attach_reconnect_session(...)` 收到这个结果后，会重新走一次最新的 attach/reconnect admission，再把它映射成当前的 typed blocked reason
- 新增测试验证旧 generation handle 不会错误拿到 claim，最终成功的 attach 必须落到新的 current generation

## 关键知识

“先 inspect、再 claim”这类 API 最容易出问题的地方，不是 happy path，而是 inspect 和 claim 之间那一小段窗口。  
如果 claim 阶段不重新确认当前状态，就会把一个本来已经过期的观察结果当成事实继续往下执行。

更稳的做法是：

- inspect 负责给调用方解释当前状态
- claim 负责在真正占有所有权前再次确认状态没变
- 一旦发现状态已经漂移，就回到最新的 typed admission，而不是硬吃旧观察结果

## 补充知识

这种 race 不一定非要靠并发测试去撞。  
在很多 runtime 里，更实用的办法是直接构造一个 stale handle，然后人为把 registry 切到新 generation，再验证 claim helper 会拒绝旧 handle。

这样测试更窄，也更稳定。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI reconnect 行为
- 这次没有进入 bridge / remote reconnect protocol
- 这次没有改变 admission inspection、unified boundary inspection 或 pending approval resolution 的外部语义
