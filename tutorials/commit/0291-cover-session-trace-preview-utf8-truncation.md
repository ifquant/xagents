# 0291 覆盖 session trace preview 的 UTF-8 截断

## 背景

上一轮修复了 runtime compaction summary 的 UTF-8 截断问题。session trace 里也有一套展示层 preview：

- trace node summary
- tool output preview
- observation preview
- JSON payload preview

这套逻辑集中在 `preview_text(...)`。当前实现已经用 `chars().take(...)` 按字符截断，不会像字节切片那样在中文或 emoji 中间 panic。但它缺少非 ASCII 回归测试。

## 本次修改

- 增加 `trace_preview_text_truncates_utf8_safely`。
- 用 121 个中文字符构造超过 120 字符的 preview 输入。
- 断言输出保留前 120 个字符并追加 `...`。

## 设计原则

展示层 helper 很容易在后续重构时被“简化”为 `value[..LIMIT]`。对 UTF-8 边界补测试，可以防止 trace/replay 展示因为非 ASCII 用户输入或 tool 输出而 panic。

这次不改变行为，只固定已有正确实现。

## 验证

```bash
cargo test -p xagents-session trace_preview_text_truncates_utf8_safely
cargo test -p xagents-session --lib
```
