# 0021 wire knowledge and action paths

## 这次改了什么

这次把 `knowledge` 和 `action` 两类 brain binding 也接进了 worker 的正式执行链路。

现在 worker 有三类明确的 provider 路径：

- 普通自然语言：走 `model provider`
- `knowledge:<query>`：走 `knowledge provider`
- `action:<name>:<json>`：走 `action provider`

这样 profile 里的三类 brain binding，终于都不只是“注册了名字”，而是真的能被 runtime 消费。

## 为什么不把它们继续塞进 model path

因为这三类能力本质不同：

- model 是生成/推理
- knowledge 是检索/读取外脑
- action 是触发外部动作

如果在 runtime 里把它们混成一条“模型帮你决定一切”的路径，后面会很难把权限、预算、失败恢复和可观测性拆开。

所以这一步先做显式路径，而不是追求表面上的“更智能”。

## 这次的输入约定

当前 worker 支持这些明确前缀：

```text
knowledge:<query>
action:<name>:<json>
```

例如：

```text
knowledge:workspace layout
action:plan_step:{"step":"inspect"}
```

这是一个过渡阶段设计。它的价值不在于用户体验已经最终成型，而在于 runtime 的能力边界已经被明确钉住。

## runtime 现在怎么分流

worker 收到 prompt 后，先判断是不是 tool path：

- `shell:`
- `search:`
- `fs:read:`
- `fs:list:`

不是 tool path 之后，再看是不是显式 brain path：

- `knowledge:`
- `action:`

如果都不是，就按普通自然语言走 `model provider`。

如果 profile 没配对应 binding，而 prompt 又显式要求该能力，runtime 会直接报错，而不是偷偷回退到别的执行方式。

这个行为很关键，因为它能避免“配置缺失时系统静默失真”。

## 为什么普通自然语言还保留 placeholder fallback

因为当前还有一些 profile 可能没有 model binding，但 Phase 1 运行时骨架仍然需要一个最低限度的兜底路径。

所以：

- 显式 `knowledge:` / `action:` 缺 binding 时直接失败
- 普通自然语言缺 model binding 时仍可回退到 placeholder tool path

这是有意区分的：显式请求应该强约束，隐式请求可以暂时保守兼容。

## 这次怎么验证

执行：

```bash
cargo fmt
cargo test
```

重点覆盖：

- `knowledge` prompt 能调用 placeholder knowledge provider
- `action` prompt 能调用 placeholder action provider
- 未配置 knowledge binding 时，显式 `knowledge:` prompt 会直接失败
- 既有 model/resume 路径不回归

## 没做什么

这次没有做这些事情：

- 没让 coordinator 自动规划 `knowledge/action` 指令
- 没给 knowledge/action 增加独立事件类型
- 没接真实外部检索或动作系统
- 没改变 session 协议

## 补充知识

一个很常见的系统误区是：

为了“智能”，过早把所有能力都藏进模型提示词里。这样短期看起来省事，长期会让权限、调试、成本和失败路径全部失控。

更稳的做法通常是先把能力面显式化，再决定哪些显式能力应该由 planner 自动选择。
