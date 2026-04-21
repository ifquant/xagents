# 0284 对齐 tool spec schema 与执行期校验

## 背景

前几轮已经把 `shell`、`filesystem`、`search` 的执行期校验收紧：

- `shell.command` 必须存在且非空
- `filesystem.action` 必须存在，且只支持 `read` / `list`
- `filesystem.path` 必须存在且非空
- `search.pattern` 和 `search.path` 必须存在且非空

但 `ToolSpec.input_schema` 仍只声明了 `required` 字段，没有把非空约束和枚举约束暴露给 planner / profile / 上层 UI。这样上游只能知道“字段必须有”，却不知道空字符串同样会被 executor 拒绝。

## 本次修改

- 给 `shell.command` schema 增加 `type: string` 和 `minLength: 1`。
- 给 `filesystem.path` schema 增加 `type: string` 和 `minLength: 1`。
- 给 `filesystem.action` schema 增加 `enum: ["read", "list"]`。
- 给 `search.pattern`、`search.path` schema 增加 `type: string` 和 `minLength: 1`。
- 把 `Validation` 加入 `shell` 和 `search` 的 `error_kinds`，匹配 executor 的实际返回。
- 增加 `tool_specs_express_executor_validation_contracts` 测试，防止 schema 再次落后于执行期校验。

## 设计原则

tool schema 是 planner 和外层控制面的契约，不只是文档。只在 executor 里拒绝空字段，会让上游先生成明显无效的 tool call，再靠失败路径修正。

更好的边界是：

- schema 尽量表达静态可知的约束
- executor 继续保留运行时防线
- test 同时固定二者的对应关系

这样即使模型或 profile 层没有做完整 JSON Schema 校验，执行层仍然安全；如果上游支持 schema 校验，则可以更早拦住无效请求。

## 验证

```bash
cargo test -p xagents-tools
```
