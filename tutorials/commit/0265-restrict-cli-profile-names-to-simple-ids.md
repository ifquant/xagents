# 0265 限制 CLI profile 名为简单 id

## 背景

CLI 通过 `--profiles-dir` 和 `--profile` 找到 profile 文件：

```text
profiles_dir / "<profile>.json"
```

前面的安全收口已经让 profile 内容在 runtime 入口接受能力校验，但 profile 文件名本身还没有限制。如果用户把 `--profile` 写成 `../escape` 或 `nested/profile`，路径拼接会越过当前 `profiles_dir` 的简单命名约定。

这类输入不应该被解释成路径。切换 profile 根目录应该使用 `--profiles-dir`，`--profile` 只应该是 profile id。

## 本次修改

- 新增 `validate_profile_name(...)`。
- `load_profile(...)` 在调用 `AgentProfile::path_in(...)` 前先校验 profile 名。
- 允许的 profile 名只包含：
  - ASCII 字母和数字
  - `-`
  - `_`
  - `.`
- 拒绝空字符串、`.`、`..`、带路径分隔符的名字、绝对路径和空格。
- README 同步说明 `--profile` 与 `--profiles-dir` 的职责边界。

## 取舍

这次只限制 CLI 的 profile 参数，不改 `AgentProfile::path_in(...)`。

原因是 `AgentProfile::path_in(...)` 是底层路径构造 helper，测试和库调用方可能用它构造临时文件；而 CLI 是接收用户输入的位置，最适合把“profile 名不是路径”这条产品语义固定下来。

一个小知识点：配置文件加载通常有两层输入：目录和名字。目录可以是路径，名字不应该再偷偷变成路径，否则用户界面上的两个参数边界会被打穿。

## 验证

```bash
cargo test -p xagents-cli profile_name
```
