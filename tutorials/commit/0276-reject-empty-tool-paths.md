# 0276 拒绝空字符串工具路径

## 背景

0275 已经要求 `filesystem` 和 `search` 必须显式提供 required 字符串参数。继续检查时，还剩一个边界：字段存在但值为空字符串。

在 Rust 的 `Path::new("")` 语义里，空路径会被 join 到当前工作目录。也就是说：

- `fs:list:` 可能退化成列出工作区根目录。
- `search:needle:` 可能退化成搜索工作区根目录。

这仍然是 malformed call，不应该被解释成一个有效 readonly 操作。

## 本次修改

- 新增 `required_non_empty_string_argument(...)` helper。
- `filesystem.path` 必须是非空字符串。
- `search.pattern` 必须是非空字符串。
- `search.path` 必须是非空字符串。
- 新增测试：
  - `filesystem_rejects_empty_path_argument`
  - `search_rejects_empty_path_argument`

## 设计原则

空字符串不是清晰的路径选择。合法调用如果想表达当前目录，应显式传 `"."`，而不是传 `""` 依赖路径库的默认解释。

这让工具边界更可审计：

- `path == "."` 表示调用方明确选择工作区根。
- `path == ""` 表示 malformed input。

## 验证

```bash
cargo test -p xagents-tools filesystem_rejects_empty_path_argument
cargo test -p xagents-tools search_rejects_empty_path_argument
cargo test -p xagents-tools search_treats_dash_prefixed_pattern_as_data
```
