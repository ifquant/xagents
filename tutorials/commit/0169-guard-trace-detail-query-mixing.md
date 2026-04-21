# 0169 - 阻止 trace detail 混用 query 参数

## 背景

`xagents trace` 实际有两个模式：

- `trace <session-id>`：列出某个 session 下的 planning trace summary，并支持筛选、排序、分页和 group-by
- `trace <session-id> <trace-id>`：查看某一条 planning trace 的 detail 事件链

之前这两个模式共用同一组 CLI 参数。如果用户在 detail 模式下继续传 `--path`、`--sort` 或 `--group-by`，程序会直接打印 detail，并静默忽略这些 query 参数。这种行为不利于排查问题：用户会以为自己过滤了某条 trace，但实际没有任何过滤生效。

## 改动

这次做了三件事：

- 在 CLI 入口增加 guard：detail 模式下只允许 `<session-id> <trace-id>` 和默认参数
- 如果 detail 模式混用了 query/filter/sort/pagination/time-window 参数，直接返回错误
- README 同步说明 `trace` 的 summary query 模式与 detail replay 模式互斥

同时补充了两个容易误解的 README 文案：

- `resume` 是只读回放并打印恢复上下文，不会继续执行任务
- `schema` 是把 JSON schema bundle 打印到 stdout，不会自动写入文件

## 入门补充：为什么要拒绝而不是忽略

CLI 参数如果被静默忽略，用户很难判断是“查询没有命中”，还是“参数根本没有参与执行”。对调试类命令来说，显式失败通常比宽容解析更可靠。

这次选择在 detail 模式拒绝 query 参数，是因为 detail replay 的输入已经由 `trace_id` 唯一确定，再传筛选、排序或聚合参数没有明确语义。

## 验证

本提交本地验证：

```bash
cargo fmt --check
cargo test -p xagents-cli
cargo test -p xagents-cli --no-run
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
cargo run -q -p xagents-cli -- trace --help
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
for needle in ["互斥模式", "不会继续执行任务", "stdout"]:
    assert needle in readme
PY
```

## 未覆盖项

- 没有改 trace summary/query 输出格式
- 没有改 trace detail 输出格式
- 没有改 session/runtime/brains 行为
