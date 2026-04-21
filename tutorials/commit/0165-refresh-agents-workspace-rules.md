# 0165 - 刷新 AGENTS workspace 规则

## 背景

`AGENTS.md` 还停留在仓库早期状态：里面写着当前没有 commit、只有 `claude-code-tangtao.tar.gz`、没有项目级测试命令、正式源码还没有展开。

这些规则曾经是事实，但现在已经过期。当前仓库已经是一个 Rust workspace，包含 7 个 crate、README、profiles、notes、CI workflow、package gate 和连续的 commit tutorials。如果后续 agent 继续按旧规则工作，会误判目标目录和验证命令。

## 改动

这次只更新 repo-local collaboration rules：

- 把当前事实改成 Rust workspace + 7 crates
- 保留 `claude-code-tangtao.tar.gz` 是原始参考归档、默认不能触碰的约束
- 增加真实目录导航和 crate 分层说明
- 把常用命令改成当前 Cargo / CI 质量门
- 把“没有项目级测试命令”的验收规则替换成真实验证策略
- 保留并扩展自动提交、强提交信息、中文 commit tutorial 的协作规则

## 关键知识

`AGENTS.md` 是后续 agent 的入口上下文。它不只是说明文档，而是会直接影响后续 agent 的行为边界。

当仓库从“研究归档阶段”演进到“有正式 workspace 和 CI”后，如果 AGENTS 不同步，常见后果是：

- agent 以为不能运行 `cargo test`
- agent 以为源码还没展开
- agent 只做事实核对，不敢改代码
- agent 忽略 CI/package gate

所以这类规则文件需要跟仓库状态一起演进。

## 补充知识

### 1. 子仓规则要比父级规则更具体

父级 `/Users/dev/workspace2/agents_research/AGENTS.md` 只负责说明 workspace 不应被当成一个整体 codebase。`xagents/AGENTS.md` 则应该写清当前 repo 的真实命令、目录和边界。

这次更新没有复制父级大段规则，而是保留“父级规则 by reference”，把重点放在 `xagents` 自己的事实。

### 2. 验证命令也属于协作契约

如果 AGENTS 里只写“运行测试”，不同 agent 可能会各自猜：

- `cargo test`
- `cargo test --workspace`
- `cargo test --all-targets --all-features`
- 只跑某个 crate

把 CI 质量门写成明确命令，可以减少协作漂移。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
for path in [Path("AGENTS.md"), Path("tutorials/commit/0165-refresh-agents-workspace-rules.md")]:
    text = path.read_text()
    fence = "`" * 3
    assert text.count(fence) % 2 == 0
PY
```

## 未覆盖项

- 没有改父级 `/Users/dev/workspace2/agents_research/AGENTS.md`
- 没有调整 CI workflow
- 没有改任何 Rust 代码
