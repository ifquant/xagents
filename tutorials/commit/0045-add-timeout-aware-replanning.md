# 0045 add timeout-aware replanning

这次继续把 control path 补齐，目标是让 `timeout` 也进入已经成型的 observation -> planner -> follow-up 闭环。

到上一步为止，runtime 已经能处理这些可恢复控制路径：

- `ToolFailureObservation`
- `ReviewObservation`
- `PermissionDeniedObservation`

但 timeout 还比较落后：

- tool timeout 会写 `SessionTimedOut`
- brain timeout 会直接变成 `"brain execution timed out"`
- 然后大多只会终止

这和前面已经做出来的其他控制路径不对称。

## 为什么 timeout 不应该只算 generic failure

表面上看，timeout 也属于失败。  
但从 agent 行为角度，它和普通执行失败并不完全一样：

- 普通 failure：动作已经执行，结果是错误
- timeout：动作没有在预算内结束，通常意味着应该换更快、更保守的策略

这两种情况后面最合理的恢复动作，往往不同。

所以这次没有继续把 timeout 混在 `ToolFailureObservation` 里，而是单独加了：

- `TimeoutObservation`

这是值得的，因为以后 planner 如果要做更细的恢复，就必须知道：

- 是执行报错
- 还是执行超时

## 这次改了什么

### 1. 新增 `TimeoutObservation`

位置：

- `crates/core/src/lib.rs`

结构很小：

```rust
pub struct TimeoutObservation {
    pub originating_request: String,
    pub timeout_kind: String,
    pub detail: String,
}
```

这里先只保留最小字段：

- 原始请求
- 超时类别
- 说明文本

这已经足够支持 follow-up 恢复，不需要一上来就把 schema 做得很重。

### 2. built-in planner 学会识别 timeout observation

位置：

- `crates/brains/src/lib.rs`
- `crates/runtime/src/lib.rs`

现在 placeholder planner 和 runtime 的 follow-up 识别逻辑都把：

- `TimeoutObservation`

视作 control observation。

这意味着 timeout 终于和 failure/review/deny 一样，能重新回到 planner。

### 3. runtime 在超时后会先尝试 planner recovery

位置：

- `crates/runtime/src/lib.rs`

现在：

- brain timeout
- tool timeout

在 `critic` 不参与的前提下，都会先构造 `TimeoutObservation`，再交给 planner 判断有没有替代动作。

如果 planner 给出替代动作，就继续；
如果没有，就保持原来的超时终止。

这个设计依然是保守的：

- 不是“超时一定继续”
- 而是“超时可以继续恢复”

## 为什么这一步很重要

因为超时是 agent runtime 里非常常见的一类控制事件。

如果系统对：

- failure
- review
- deny

都能做恢复，但一到 timeout 就直接死掉，那它在真实执行里还是会显得不够稳。

这次补完之后，control path 已经越来越对称：

- failure -> planner
- review -> planner
- deny -> planner
- timeout -> planner

这比之前更接近一个真正会“调整策略”的协调器。

## 一个很关键的测试取舍

这次 recovery 用例我最后选的是：

- `shell:sleep 2`
- `timeout_secs = 1`
- recovery 动作是一个很快的 `printf`

而不是把 timeout 设成 `0`。

原因很简单：

- `timeout=0` 往往会把 recovery 自己也一起秒杀
- 这样测试测不出来“planner 有没有给出替代动作”

用一个“慢初始动作 + 快恢复动作”的组合，才更能验证 timeout-aware replanning 本身。

## 两个容易忽略的工程点

### 1. timeout recovery 不应该绕过 timeout 事实

即使后面恢复成功了：

- `SessionTimedOut`

这类事件仍然应该先落盘。

因为从审计角度看，原始动作确实超时过；  
恢复成功只是后续系统改道了，不应该抹掉原始超时事实。

### 2. timeout strategy 和 critic policy 还是两回事

这次 timeout recovery 依旧遵守和前面一致的原则：

- `critic` 优先级不被偷偷改掉
- 只有在不走 critic 的场景里，planner 才接手恢复

这让 timeout 演进和前面几条控制路径保持了同样的 policy discipline。

## 验证

补了这些测试：

- `TimeoutObservation` round-trip
- placeholder planner 能识别 timeout observation
- model-backed router 能识别 timeout observation
- tool timeout 在 `critic` 关闭时可以触发 recovery follow-up

最后运行：

```bash
cargo fmt
cargo test
```

全部通过。
