# 0044 add permission denied replanning

这次继续补 control path，但目标不是再发明一个新角色，而是把“审批拒绝”也放进已经逐渐稳定下来的观察-规划闭环。

到这一步，runtime 已经有这些路径：

- success observation -> planner follow-up
- failure observation -> planner follow-up
- review observation -> critic 或 planner follow-up

可 `permission deny` 还比较原始：

- 工具请求被拒绝
- 记录 `ToolCallDenied`
- 任务直接结束

这在最小骨架阶段可以接受，但如果目标是接近 Claude Code 风格，就不够了。  
因为真实 agent 很常见的一种能力就是：

- 某个动作不被允许
- 换一个更保守的动作继续推进

## 这次改了什么

### 1. 新增 `PermissionDeniedObservation`

位置：

- `crates/core/src/lib.rs`

结构很小：

```rust
pub struct PermissionDeniedObservation {
    pub originating_request: String,
    pub tool_name: String,
    pub denial_reason: String,
}
```

这一步的意义在于，把“审批拒绝”从单纯事件日志，提升成 coordinator / planner 可以处理的正式 observation。

### 2. built-in planner 学会识别 deny observation

位置：

- `crates/brains/src/lib.rs`
- `crates/runtime/src/lib.rs`

现在 placeholder planner 和 runtime 的 follow-up 识别逻辑都把：

- `PermissionDeniedObservation`

当成 control observation。也就是说，deny 终于不再只是“失败后结束”，而是和别的控制输入一样，可以回到 planner。

### 3. deny 分支开始支持 recovery-style replanning

位置：

- `crates/runtime/src/lib.rs`

新的行为是：

1. `ToolCallDenied` 事件先照常写入
2. runtime 构造 `PermissionDeniedObservation`
3. 把它交给 planner/router
4. 如果 planner 给出替代动作，就继续执行
5. 如果 planner 没给出动作，仍保持原来的终止行为

这个设计是保守的：

- 它没有强迫 deny 一定继续
- 只是给 deny 一个继续恢复的机会

## 为什么 deny 不等于 failure

这是一个很容易混淆，但很重要的点。

### failure

意思更接近：

- 你已经执行了
- 但执行过程出错了

### permission deny

意思更接近：

- 你还没执行
- 系统先在 policy 层把这个动作拦下来了

这两者都属于 control path，但语义不同。  
所以这次没有把 deny 硬塞进 `ToolFailureObservation`，而是单独做成 `PermissionDeniedObservation`。

这是对的，因为后面 planner 真要做更细的恢复策略时，必须知道：

- 是执行失败
- 还是根本没获批

## 为什么这一步值钱

因为它让系统第一次有机会做这种事情：

- shell 不允许
- 改走 filesystem
- 或改走 knowledge

也就是从“审批拒绝 = 结束”推进到“审批拒绝 = 重新考虑策略”。

这才更像 agent，而不是脚本执行器。

## 一个关键的保守点

这次没有改动默认权限模型本身：

- gate 还是先按原规则拒绝
- 没有偷偷绕过 deny

真正新增的是：

- deny 之后给 planner 一次恢复机会

这和直接放宽权限完全不是一回事。

从工程上看，这是更安全的演进方式。

## 两个容易忽略的工程点

### 1. deny recovery 需要依赖真正可用的替代动作

测试里我特意用了一个场景：

- `shell` 被拒绝
- `filesystem` 仍允许

这能说明 recovery 测试验证的是：

- “planner 会不会换动作”

而不是：

- “是不是所有工具都一样继续被拒”

### 2. 事件落盘顺序仍然要保留 deny 事实

即使后面恢复成功，`ToolCallDenied` 事件也必须先落盘。

因为从审计角度看：

- 原始动作确实被拒绝过
- 后续只是系统换了条路

这个事实不能因为恢复成功就消失。

## 验证

补了这些测试：

- `PermissionDeniedObservation` round-trip
- placeholder planner 能识别结构化 deny observation
- runtime 在 deny 后可以根据 planner 给出的替代动作继续执行

最后运行：

```bash
cargo fmt
cargo test
```

全部通过。
