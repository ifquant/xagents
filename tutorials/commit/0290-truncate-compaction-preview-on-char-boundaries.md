# 0290 按字符边界截断 compaction preview

## 背景

`HistoryWindowCompactionHook` 会把 `final_output` 的第一行写进 compaction summary，作为恢复上下文时的人类可读预览。

之前的实现用 `preview[..80]` 截断字符串。这个写法按字节切片，在 ASCII 输出里没有问题，但遇到中文、emoji 或其他多字节 UTF-8 字符时，如果第 80 个字节落在字符中间，就会 panic。

## 本次修改

- 新增 `HistoryWindowCompactionHook::preview_final_output(...)`。
- 用 `chars().take(80)` 按字符边界截断。
- 只有存在第 81 个字符时才追加 `...`。
- 增加 `history_window_compaction_preview_truncates_utf8_safely` 测试，用 81 个中文字符覆盖非 ASCII 长输出。

## 设计原则

compaction summary 是运行时稳定性路径的一部分，不能因为用户输出包含非 ASCII 文本而 panic。

Rust 字符串切片必须落在 UTF-8 边界上；如果只是做展示预览，按 `char` 截断比按字节截断更符合语义，也足够简单。

## 验证

```bash
cargo test -p xagents-runtime history_window_compaction_preview_truncates_utf8_safely
cargo test -p xagents-runtime --lib
```
