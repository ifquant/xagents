# 0176 - 澄清 web tool stub 状态

## 背景

`crates/tools` 里的 `BasicToolExecutor` 当前注册了四个 tool spec：

- `shell`
- `filesystem`
- `search`
- `web`

其中前三个是可执行基础工具，`web` 目前只是预留入口。执行 `web` 时会返回 `ToolErrorKind::NotImplemented`，错误信息是 `web tool is reserved for a later phase`。

README 里有两处描述不完全一致：当前状态只说“三个基础工具”，而目录树和 tools 小节又提到 `web stub`。这不会影响运行，但会让读者不清楚 `web` 到底是不是已经可用。

## 改动

这次只更新 README：

- 当前状态改成“三个可执行基础工具，以及预留的 `web` stub”
- tools 小节说明 `web` 已注册 tool spec，但当前会返回 `NotImplemented`

没有改 tools crate 行为。

## 入门补充：stub 和可执行工具的区别

stub 的价值是先固定协议入口和权限形状，让后续实现可以沿着已有 tool spec 接入。但 stub 不代表能力已经可用。

当前 `web` 的状态就是这样：它已经出现在 tool 列表里，并声明了网络权限级别；但实际执行会明确失败，避免调用方误以为已经完成网络浏览能力。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "三个可执行基础工具" in readme
assert "预留的 `web` stub" in readme
assert "ToolErrorKind::NotImplemented" not in readme
assert "NotImplemented" in readme
PY
```

## 未覆盖项

- 没有实现 web tool
- 没有改 tool spec
- 没有改 runtime / planner 对 web path 的处理
