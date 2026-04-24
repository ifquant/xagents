## 背景

上一提交给 `PendingToolApprovalHandle` 加了 typed resolution inspection，目标是让调用方在真正执行 approve / deny 之前，先知道这个 handle 现在是不是还能 resolve。

代码审查指出了一个边界漏洞：runtime 已经支持“只有 event log、没有 snapshot”时恢复 pending approval，但这种 handle 虽然能被 inspect 出来，却还不能真的走 approve / deny。此前的新 API 却把它误报成了 `Resolvable`。

## 主要目标

把 resolution admission 改成更真实地反映当前能力：

- 真正可 resolve 的 handle 才返回 `Resolvable`
- event-only pending approval 但缺 snapshot 的情况，单独返回显式状态
- 不再让调用方先拿到“可 resolve”的信号，再在真正 approve / deny 时才报错

## 改动概览

- 为 `PendingToolApprovalResolutionInspection` 新增 `MissingSnapshot`
- `inspect_pending_tool_approval_handle(...)` 在 `task_id == None` 的 event-only handle 上返回 `MissingSnapshot`
- 新增 runtime 回归测试，覆盖 event-only handle 的 resolution inspection

## 关键知识

控制面 inspection 的价值，不只是“把错误提前一点”，而是“把错误从字符串变成结构化边界”。这次如果继续让 event-only handle 报 `Resolvable`，调用方就必须在下一步真正执行 approve / deny 时再解析错误文案，typed admission 的意义就打折了。

## 补充知识

这里也说明一个常见分层原则：恢复能力和执行能力不一定同步。`session` 层可以从 event log 恢复出 pending approval，说明“这个审批请求存在过且现在还挂着”；但 `runtime` 层当前的 approve / deny 实现仍然依赖 snapshot。两个事实可以同时成立，所以最好的 API 不是强行对齐成一个假象，而是把中间差异显式暴露出来。

另一个经验是，review-fix 不一定总是“把现有状态重命名一下”。如果审查指出的是“当前 enum 少了一个真实世界状态”，那就应该加状态，而不是把它硬塞进已有分支。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有引入独立 `request_id`
- 这次没有改变 approve / deny 仍依赖 snapshot 的事实
- 这次没有推进 CLI 或 bridge control plane
