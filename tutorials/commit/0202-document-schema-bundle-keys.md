# 0202 记录 schema bundle 顶层 key

## 背景

README 里已经有 `cargo run -p xagents-cli -- schema` 示例，但只说它会打印 schema bundle，没有说明 bundle 顶层包含哪些 key。

当前 `xagents-protocol` 导出的 `SchemaBundle` 包含四个字段：

- `execution_event`
- `tool_call`
- `tool_result`
- `session_snapshot`

把这些 key 写进 README，可以让读者不用先运行命令或翻 `protocol` crate，就知道 schema 输出的大致结构。

## 本次修改

- 在 schema 命令示例后补充 bundle 顶层 key 列表

## 取舍

这次只记录顶层结构，不展开每个 JSON Schema 的详细字段。详细 schema 仍然以 CLI 输出为准。

## 验证

```bash
tmp=$(mktemp)
cargo run -q -p xagents-cli -- schema > "$tmp"
python3 -c 'import json,sys; obj=json.load(open(sys.argv[1])); assert set(obj) == {"execution_event", "tool_call", "tool_result", "session_snapshot"}' "$tmp"
rm "$tmp"

python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
for needle in ["`execution_event`", "`tool_call`", "`tool_result`", "`session_snapshot`"]:
    assert needle in text
PY

cargo fmt --check
git diff --check
```

