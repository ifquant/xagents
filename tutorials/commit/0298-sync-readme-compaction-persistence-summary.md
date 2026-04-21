# 0298 同步 README 的 compaction 持久化摘要

## 背景

README 里已经在状态目录说明中列出了：

- `events/<session-id>.jsonl`
- `snapshots/<session-id>/<seq>.json`
- `compactions/<session-id>/<seq>.json`

但顶部能力摘要和仓库结构注释仍然只写 `event log + snapshot`。这会让读者误以为 compaction 还只是运行时内存能力，而不是正式落盘的 session state。

## 本次修改

- 将能力摘要改成 `JSONL event log + snapshot + compaction` 持久化。
- 将 `crates/session` 的目录注释改成 `JSONL event log + snapshot + compaction + resume`。

## 设计原则

README 的短摘要应该和后文的状态目录结构一致。尤其 compaction 已经有：

- 独立落盘路径
- `SessionCompaction` 类型
- schema bundle 顶层 schema
- legacy fallback 测试

因此它应该在当前能力摘要里一等出现。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "JSONL event log + snapshot + compaction" in text
assert "JSONL event log + snapshot + compaction + resume" in text
PY
```
