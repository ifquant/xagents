## 背景

`0467` 把 same-process attach/reconnect 从“只读 admission”推进成了真正的 attempt API，但 review 随后指出两个问题：

- 实现不应该只是把 inspection 结果重新包一层，而应该先走现有 attach helper，再回落到 typed blocked reason
- `attach_reconnect_session(...)` 还缺一条 pure live-cancelled 的直接测试

## 主要目标

这次 review fix 只做两件事：

- 让 `attach_reconnect_session(...)` 先调用 `attach_live_session(...)`，成功就直接返回 handle
- 补 pure live-cancelled `Some(generation)` 的直接回归测试

## 改动概览

- 调整 `attach_reconnect_session(...)` 的实现顺序
- attach 成功路径不再只是“看到 attachable 状态”，而是先复用现有 attach helper
- attach 失败后，再通过已有 admission inspection 返回 typed blocked reason
- 补一条 live-only cancelled attempt 测试

## 关键知识

当一个 API 叫“attempt”或“try_*”时，最好真的先执行那一步尝试，而不是只返回“如果你现在去试，大概会发生什么”。

这两者看起来很像，但工程语义不同：

- projection API 只是解释状态
- attempt API 应该先走真正的动作入口，再在失败时给出原因

这里的动作本身仍然是 same-process 里的轻量 attach helper，不是什么跨进程抢占；但至少它已经不再只是 inspection 的别名。

## 补充知识

review 里经常会出现一种很典型的测试洞：某个 overlap 场景测了，普通场景也测了，但“只有其中一个来源存在”的纯场景反而没直接测到。  
这次就是这样：

- overlap 的 cancelled 已测
- persisted cancelled 已测
- pure live-cancelled 还没直接锁住

把三种情况都补齐后，后续重构就不容易把 `live_generation` 弄丢。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI reconnect 行为
- 这次没有进入 bridge / remote reconnect protocol
- 这次没有改变 pending approval resolution 或 unified boundary inspection 语义
