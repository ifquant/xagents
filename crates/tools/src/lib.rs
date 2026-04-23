use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::future::pending;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::watch;
use xagents_core::{ToolCall, ToolError, ToolErrorKind, ToolPermissionLevel, ToolResult, ToolSpec};

#[derive(Clone, Debug)]
pub struct ToolContext {
    pub working_dir: PathBuf,
    pub cancellation: Option<ToolCancellation>,
}

impl ToolContext {
    #[must_use]
    pub fn new(working_dir: impl Into<PathBuf>) -> Self {
        Self {
            working_dir: working_dir.into(),
            cancellation: None,
        }
    }

    #[must_use]
    pub fn with_cancellation(mut self, cancellation: ToolCancellation) -> Self {
        self.cancellation = Some(cancellation);
        self
    }
}

#[derive(Clone, Debug)]
pub struct ToolCancellation {
    receiver: watch::Receiver<bool>,
}

#[derive(Clone, Debug)]
pub struct ToolCancellationHandle {
    sender: watch::Sender<bool>,
}

impl ToolCancellation {
    #[must_use]
    pub fn new_pair() -> (ToolCancellationHandle, Self) {
        let (sender, receiver) = watch::channel(false);
        (ToolCancellationHandle { sender }, Self { receiver })
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        *self.receiver.borrow()
    }

    pub async fn cancelled(&mut self) {
        if self.is_cancelled() {
            return;
        }
        while self.receiver.changed().await.is_ok() {
            if self.is_cancelled() {
                return;
            }
        }
    }
}

impl ToolCancellationHandle {
    pub fn cancel(&self) {
        let _ = self.sender.send(true);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        *self.sender.borrow()
    }
}

#[async_trait]
pub trait ToolOutputStream: Send {
    async fn stdout_chunk(&mut self, chunk: &str) -> Result<()>;
}

#[async_trait]
pub trait ToolExecutor: Send + Sync {
    async fn execute(&self, call: &ToolCall, context: &ToolContext) -> Result<ToolResult>;

    async fn execute_streaming(
        &self,
        call: &ToolCall,
        context: &ToolContext,
        output: &mut dyn ToolOutputStream,
    ) -> Result<ToolResult> {
        let result = self.execute(call, context).await?;
        if result.success {
            emit_buffered_stdout(output, &result).await?;
        }
        Ok(result)
    }

    fn specs(&self) -> Vec<ToolSpec>;
}

async fn emit_buffered_stdout(
    output: &mut dyn ToolOutputStream,
    result: &ToolResult,
) -> Result<()> {
    if let Some(stdout) = result.output.get("stdout").and_then(|value| value.as_str())
        && !stdout.trim().is_empty()
    {
        output.stdout_chunk(stdout).await?;
    }
    Ok(())
}

#[derive(Default)]
pub struct BasicToolExecutor;

impl BasicToolExecutor {
    fn kill_on_drop_command(program: &str) -> Command {
        let mut command = Command::new(program);
        command.kill_on_drop(true);
        command
    }

    fn validation_error(message: impl Into<String>) -> ToolResult {
        ToolResult {
            success: false,
            output: json!({}),
            error: Some(ToolError {
                kind: ToolErrorKind::Validation,
                message: message.into(),
            }),
        }
    }

    fn cancelled_result(stdout: &[u8], stderr: &[u8]) -> ToolResult {
        ToolResult {
            success: false,
            output: json!({
                "stdout": String::from_utf8_lossy(stdout).to_string(),
                "stderr": String::from_utf8_lossy(stderr).to_string(),
                "status": null,
            }),
            error: Some(ToolError {
                kind: ToolErrorKind::Cancelled,
                message: "tool execution cancelled".to_string(),
            }),
        }
    }

    fn required_string_argument<'a>(
        arguments: &'a Value,
        tool_name: &str,
        argument_name: &str,
    ) -> Result<&'a str, ToolResult> {
        arguments
            .get(argument_name)
            .and_then(Value::as_str)
            .ok_or_else(|| {
                Self::validation_error(format!(
                    "{tool_name} tool requires a string `{argument_name}` argument"
                ))
            })
    }

    fn required_non_empty_string_argument<'a>(
        arguments: &'a Value,
        tool_name: &str,
        argument_name: &str,
    ) -> Result<&'a str, ToolResult> {
        let value = Self::required_string_argument(arguments, tool_name, argument_name)?;
        if value.is_empty() {
            Err(Self::validation_error(format!(
                "{tool_name} tool requires a non-empty `{argument_name}` argument"
            )))
        } else {
            Ok(value)
        }
    }

    async fn canonical_workspace_root(&self, working_dir: &Path) -> Result<PathBuf> {
        let root = tokio::fs::canonicalize(working_dir)
            .await
            .context("canonicalize tool working directory")?;
        if !root.is_dir() {
            bail!(
                "tool working directory is not a directory: {}",
                root.display()
            );
        }
        Ok(root)
    }

    async fn resolve_workspace_path(
        &self,
        path: &str,
        working_dir: &Path,
    ) -> Result<std::result::Result<PathBuf, ToolResult>> {
        let requested = Path::new(path);
        if requested.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        }) {
            return Ok(Err(Self::validation_error(format!(
                "tool path must stay within the working directory: {path}"
            ))));
        }

        let root = self.canonical_workspace_root(working_dir).await?;
        let full_path = root.join(requested);
        let canonical = tokio::fs::canonicalize(&full_path)
            .await
            .with_context(|| format!("canonicalize tool path: {path}"))?;
        if !canonical.starts_with(&root) {
            return Ok(Err(Self::validation_error(format!(
                "tool path must stay within the working directory: {path}"
            ))));
        }
        Ok(Ok(canonical))
    }

    async fn run_shell(
        &self,
        command: &str,
        working_dir: &Path,
        cancellation: Option<ToolCancellation>,
    ) -> Result<ToolResult> {
        let root = self.canonical_workspace_root(working_dir).await?;
        let mut process = Self::kill_on_drop_command("sh");
        process.args(["-lc", command]).current_dir(root);
        let output = tokio::select! {
            () = async {
                if let Some(mut cancellation) = cancellation {
                    cancellation.cancelled().await;
                } else {
                    pending::<()>().await;
                }
            } => {
                return Ok(Self::cancelled_result(&[], &[]));
            }
            output = process.output() => output?,
        };
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if output.status.success() {
            Ok(ToolResult {
                success: true,
                output: json!({
                    "stdout": stdout,
                    "stderr": stderr,
                    "status": output.status.code(),
                }),
                error: None,
            })
        } else {
            Ok(ToolResult {
                success: false,
                output: json!({
                    "stdout": stdout,
                    "stderr": stderr,
                    "status": output.status.code(),
                }),
                error: Some(ToolError {
                    kind: ToolErrorKind::ExecutionFailed,
                    message: "shell command failed".to_string(),
                }),
            })
        }
    }

    async fn emit_stdout_utf8_chunks(
        output: &mut dyn ToolOutputStream,
        pending_utf8: &mut Vec<u8>,
        bytes: &[u8],
    ) -> Result<()> {
        pending_utf8.extend_from_slice(bytes);
        loop {
            match std::str::from_utf8(pending_utf8) {
                Ok(valid) => {
                    if !valid.trim().is_empty() {
                        output.stdout_chunk(valid).await?;
                    }
                    pending_utf8.clear();
                    break;
                }
                Err(error) => {
                    let valid_up_to = error.valid_up_to();
                    if valid_up_to > 0 {
                        let valid = std::str::from_utf8(&pending_utf8[..valid_up_to])
                            .expect("valid prefix");
                        if !valid.trim().is_empty() {
                            output.stdout_chunk(valid).await?;
                        }
                        pending_utf8.drain(..valid_up_to);
                    }

                    if let Some(error_len) = error.error_len() {
                        let invalid: Vec<_> = pending_utf8.drain(..error_len).collect();
                        let replacement = String::from_utf8_lossy(&invalid);
                        if !replacement.trim().is_empty() {
                            output.stdout_chunk(&replacement).await?;
                        }
                    } else {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    async fn run_shell_streaming(
        &self,
        command: &str,
        working_dir: &Path,
        cancellation: Option<ToolCancellation>,
        output: &mut dyn ToolOutputStream,
    ) -> Result<ToolResult> {
        let root = self.canonical_workspace_root(working_dir).await?;
        let mut child = Self::kill_on_drop_command("sh")
            .args(["-lc", command])
            .current_dir(root)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("spawn shell command")?;
        let mut stdout_pipe = child
            .stdout
            .take()
            .context("capture shell command stdout")?;
        let mut stderr_pipe = child
            .stderr
            .take()
            .context("capture shell command stderr")?;

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut pending_stdout_utf8 = Vec::new();
        let mut stdout_buffer = [0_u8; 8192];
        let mut stderr_buffer = [0_u8; 8192];
        let mut stdout_open = true;
        let mut stderr_open = true;
        let mut cancellation = cancellation;

        while stdout_open || stderr_open {
            tokio::select! {
                () = async {
                    if let Some(cancellation) = cancellation.as_mut() {
                        cancellation.cancelled().await;
                    } else {
                        pending::<()>().await;
                    }
                } => {
                    let _ = child.kill().await;
                    return Ok(Self::cancelled_result(&stdout, &stderr));
                }
                read = stdout_pipe.read(&mut stdout_buffer), if stdout_open => {
                    let read = read?;
                    if read == 0 {
                        stdout_open = false;
                    } else {
                        stdout.extend_from_slice(&stdout_buffer[..read]);
                        Self::emit_stdout_utf8_chunks(
                            output,
                            &mut pending_stdout_utf8,
                            &stdout_buffer[..read],
                        )
                        .await?;
                    }
                }
                read = stderr_pipe.read(&mut stderr_buffer), if stderr_open => {
                    let read = read?;
                    if read == 0 {
                        stderr_open = false;
                    } else {
                        stderr.extend_from_slice(&stderr_buffer[..read]);
                    }
                }
            }
        }

        if !pending_stdout_utf8.is_empty() {
            let replacement = String::from_utf8_lossy(&pending_stdout_utf8);
            if !replacement.trim().is_empty() {
                output.stdout_chunk(&replacement).await?;
            }
        }

        let status = child.wait().await?;
        let stdout = String::from_utf8_lossy(&stdout).to_string();
        let stderr = String::from_utf8_lossy(&stderr).to_string();
        if status.success() {
            Ok(ToolResult {
                success: true,
                output: json!({
                    "stdout": stdout,
                    "stderr": stderr,
                    "status": status.code(),
                }),
                error: None,
            })
        } else {
            Ok(ToolResult {
                success: false,
                output: json!({
                    "stdout": stdout,
                    "stderr": stderr,
                    "status": status.code(),
                }),
                error: Some(ToolError {
                    kind: ToolErrorKind::ExecutionFailed,
                    message: "shell command failed".to_string(),
                }),
            })
        }
    }

    async fn run_filesystem(&self, arguments: &Value, working_dir: &Path) -> Result<ToolResult> {
        let action = match Self::required_string_argument(arguments, "filesystem", "action") {
            Ok(action) => action,
            Err(error) => return Ok(error),
        };
        if !matches!(action, "read" | "list") {
            return Ok(ToolResult {
                success: false,
                output: json!({ "action": action }),
                error: Some(ToolError {
                    kind: ToolErrorKind::Validation,
                    message: format!("unsupported filesystem action: {action}"),
                }),
            });
        }
        let path = match Self::required_non_empty_string_argument(arguments, "filesystem", "path") {
            Ok(path) => path,
            Err(error) => return Ok(error),
        };
        let full_path = match self.resolve_workspace_path(path, working_dir).await? {
            Ok(full_path) => full_path,
            Err(error) => return Ok(error),
        };
        match action {
            "read" => {
                let content = tokio::fs::read_to_string(&full_path).await?;
                Ok(ToolResult {
                    success: true,
                    output: json!({ "path": full_path, "content": content }),
                    error: None,
                })
            }
            "list" => {
                let mut dir = tokio::fs::read_dir(&full_path).await?;
                let mut entries = Vec::new();
                while let Some(entry) = dir.next_entry().await? {
                    entries.push(entry.file_name().to_string_lossy().to_string());
                }
                entries.sort();
                Ok(ToolResult {
                    success: true,
                    output: json!({ "path": full_path, "entries": entries }),
                    error: None,
                })
            }
            _ => unreachable!("unsupported filesystem actions return before path resolution"),
        }
    }

    async fn run_search(&self, arguments: &Value, working_dir: &Path) -> Result<ToolResult> {
        let pattern = match Self::required_non_empty_string_argument(arguments, "search", "pattern")
        {
            Ok(pattern) => pattern,
            Err(error) => return Ok(error),
        };
        let path = match Self::required_non_empty_string_argument(arguments, "search", "path") {
            Ok(path) => path,
            Err(error) => return Ok(error),
        };
        let full_path = match self.resolve_workspace_path(path, working_dir).await? {
            Ok(full_path) => full_path,
            Err(error) => return Ok(error),
        };
        let root = self.canonical_workspace_root(working_dir).await?;
        let relative_path = full_path.strip_prefix(&root).unwrap_or(&full_path);
        let search_path = if relative_path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            relative_path
        };
        let output = match Self::kill_on_drop_command("rg")
            .arg("--line-number")
            .arg("--color")
            .arg("never")
            .arg("--")
            .arg(pattern)
            .arg(search_path)
            .current_dir(&root)
            .output()
            .await
        {
            Ok(output) => output,
            Err(_) => {
                Self::kill_on_drop_command("grep")
                    .arg("-R")
                    .arg("-n")
                    .arg("--")
                    .arg(pattern)
                    .arg(search_path)
                    .current_dir(&root)
                    .output()
                    .await?
            }
        };
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        Ok(ToolResult {
            success: output.status.success(),
            output: json!({
                "stdout": stdout,
                "stderr": stderr,
                "status": output.status.code(),
            }),
            error: if output.status.success() {
                None
            } else {
                Some(ToolError {
                    kind: ToolErrorKind::ExecutionFailed,
                    message: "search command failed".to_string(),
                })
            },
        })
    }

    fn web_stub(&self) -> ToolResult {
        ToolResult {
            success: false,
            output: json!({ "status": "not_implemented" }),
            error: Some(ToolError {
                kind: ToolErrorKind::NotImplemented,
                message: "web tool is reserved for a later phase".to_string(),
            }),
        }
    }
}

#[async_trait]
impl ToolExecutor for BasicToolExecutor {
    async fn execute(&self, call: &ToolCall, context: &ToolContext) -> Result<ToolResult> {
        match call.tool_name.as_str() {
            "shell" => {
                let command = match Self::required_non_empty_string_argument(
                    &call.arguments,
                    "shell",
                    "command",
                ) {
                    Ok(command) => command,
                    Err(error) => return Ok(error),
                };
                self.run_shell(command, &context.working_dir, context.cancellation.clone())
                    .await
            }
            "filesystem" => {
                self.run_filesystem(&call.arguments, &context.working_dir)
                    .await
            }
            "search" => self.run_search(&call.arguments, &context.working_dir).await,
            "web" => Ok(self.web_stub()),
            other => Ok(ToolResult {
                success: false,
                output: json!({ "tool_name": other }),
                error: Some(ToolError {
                    kind: ToolErrorKind::Validation,
                    message: format!("unknown tool: {other}"),
                }),
            }),
        }
    }

    async fn execute_streaming(
        &self,
        call: &ToolCall,
        context: &ToolContext,
        output: &mut dyn ToolOutputStream,
    ) -> Result<ToolResult> {
        match call.tool_name.as_str() {
            "shell" => {
                let command = match Self::required_non_empty_string_argument(
                    &call.arguments,
                    "shell",
                    "command",
                ) {
                    Ok(command) => command,
                    Err(error) => return Ok(error),
                };
                self.run_shell_streaming(
                    command,
                    &context.working_dir,
                    context.cancellation.clone(),
                    output,
                )
                .await
            }
            _ => {
                let result = self.execute(call, context).await?;
                if result.success {
                    emit_buffered_stdout(output, &result).await?;
                }
                Ok(result)
            }
        }
    }

    fn specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: "shell".to_string(),
                input_schema: json!({
                    "type": "object",
                    "required": ["command"],
                    "properties": {
                        "command": { "type": "string", "minLength": 1 }
                    }
                }),
                output_schema: json!({ "type": "object", "properties": { "stdout": { "type": "string" } } }),
                permission: ToolPermissionLevel::Execute,
                auto_allowed: false,
                streaming: true,
                error_kinds: vec![
                    ToolErrorKind::Validation,
                    ToolErrorKind::ExecutionFailed,
                    ToolErrorKind::Timeout,
                    ToolErrorKind::Cancelled,
                ],
            },
            ToolSpec {
                name: "filesystem".to_string(),
                input_schema: json!({
                    "type": "object",
                    "required": ["action", "path"],
                    "properties": {
                        "action": { "type": "string", "enum": ["read", "list"] },
                        "path": { "type": "string", "minLength": 1 }
                    }
                }),
                output_schema: json!({ "type": "object" }),
                permission: ToolPermissionLevel::ReadOnly,
                auto_allowed: true,
                streaming: false,
                error_kinds: vec![
                    ToolErrorKind::Validation,
                    ToolErrorKind::ExecutionFailed,
                    ToolErrorKind::Timeout,
                ],
            },
            ToolSpec {
                name: "search".to_string(),
                input_schema: json!({
                    "type": "object",
                    "required": ["pattern", "path"],
                    "properties": {
                        "pattern": { "type": "string", "minLength": 1 },
                        "path": { "type": "string", "minLength": 1 }
                    }
                }),
                output_schema: json!({ "type": "object" }),
                permission: ToolPermissionLevel::ReadOnly,
                auto_allowed: true,
                streaming: false,
                error_kinds: vec![
                    ToolErrorKind::Validation,
                    ToolErrorKind::ExecutionFailed,
                    ToolErrorKind::Timeout,
                ],
            },
            ToolSpec {
                name: "web".to_string(),
                input_schema: json!({ "type": "object" }),
                output_schema: json!({ "type": "object" }),
                permission: ToolPermissionLevel::Network,
                auto_allowed: false,
                streaming: false,
                error_kinds: vec![ToolErrorKind::NotImplemented],
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use tokio::time::{Duration, timeout};
    use xagents_core::{AgentId, ToolCall, ToolCallId};

    #[derive(Default)]
    struct CapturedOutputStream {
        stdout_chunks: Vec<String>,
    }

    #[async_trait]
    impl ToolOutputStream for CapturedOutputStream {
        async fn stdout_chunk(&mut self, chunk: &str) -> Result<()> {
            self.stdout_chunks.push(chunk.to_string());
            Ok(())
        }
    }

    #[test]
    fn shell_tool_spec_is_not_auto_allowed() {
        let executor = BasicToolExecutor;
        let specs = executor.specs();
        let shell = specs
            .iter()
            .find(|spec| spec.name == "shell")
            .expect("shell spec");

        assert_eq!(shell.permission, ToolPermissionLevel::Execute);
        assert!(!shell.auto_allowed);
    }

    #[test]
    fn tool_specs_only_mark_readonly_tools_auto_allowed() {
        let executor = BasicToolExecutor;
        let specs = executor.specs();

        for spec in specs {
            match spec.permission {
                ToolPermissionLevel::ReadOnly => {
                    assert!(spec.auto_allowed, "{} should be auto-allowed", spec.name);
                }
                ToolPermissionLevel::Execute
                | ToolPermissionLevel::Write
                | ToolPermissionLevel::Network => {
                    assert!(
                        !spec.auto_allowed,
                        "{} must not be auto-allowed for {:?}",
                        spec.name, spec.permission
                    );
                }
            }
        }
    }

    #[test]
    fn tool_specs_express_executor_validation_contracts() {
        let executor = BasicToolExecutor;
        let specs = executor.specs();
        let find_spec = |name: &str| {
            specs
                .iter()
                .find(|spec| spec.name == name)
                .unwrap_or_else(|| panic!("{name} spec"))
        };

        let shell = find_spec("shell");
        assert_eq!(shell.input_schema["properties"]["command"]["minLength"], 1);
        assert!(shell.error_kinds.contains(&ToolErrorKind::Validation));
        assert!(shell.error_kinds.contains(&ToolErrorKind::Timeout));
        assert!(shell.error_kinds.contains(&ToolErrorKind::Cancelled));

        let filesystem = find_spec("filesystem");
        assert_eq!(
            filesystem.input_schema["properties"]["path"]["minLength"],
            1
        );
        assert_eq!(
            filesystem.input_schema["properties"]["action"]["enum"],
            json!(["read", "list"])
        );
        assert!(filesystem.error_kinds.contains(&ToolErrorKind::Validation));
        assert!(filesystem.error_kinds.contains(&ToolErrorKind::Timeout));

        let search = find_spec("search");
        assert_eq!(search.input_schema["properties"]["pattern"]["minLength"], 1);
        assert_eq!(search.input_schema["properties"]["path"]["minLength"], 1);
        assert!(search.error_kinds.contains(&ToolErrorKind::Validation));
        assert!(search.error_kinds.contains(&ToolErrorKind::Timeout));
    }

    #[tokio::test]
    async fn shell_runs_from_canonical_working_directory() {
        let dir = tempdir().expect("tempdir");
        let link = dir.path().join("workspace-link");
        let workspace = dir.path().join("workspace");
        tokio::fs::create_dir(&workspace)
            .await
            .expect("workspace dir");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&workspace, &link).expect("workspace symlink");

        let working_dir = if cfg!(unix) { &link } else { &workspace };
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({ "command": "pwd" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(working_dir.to_path_buf()))
            .await
            .expect("execute");

        assert!(result.success);
        assert_eq!(
            result.output["stdout"].as_str().expect("stdout").trim(),
            tokio::fs::canonicalize(&workspace)
                .await
                .expect("canonical workspace")
                .to_string_lossy()
        );
    }

    #[tokio::test]
    async fn shell_execute_streaming_emits_stdout_before_completion() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({ "command": "printf 'first\\n'; sleep 0.05; printf 'second\\n'" }),
            requested_by: AgentId::new(),
        };
        let mut output = CapturedOutputStream::default();

        let result = executor
            .execute_streaming(
                &call,
                &ToolContext::new(dir.path().to_path_buf()),
                &mut output,
            )
            .await
            .expect("execute streaming");

        assert!(result.success);
        assert_eq!(result.output["stdout"], "first\nsecond\n");
        assert_eq!(output.stdout_chunks, vec!["first\n", "second\n"]);
    }

    #[tokio::test]
    async fn shell_execute_streaming_preserves_split_utf8_stdout_chunks() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({
                "command": "head -c 8191 /dev/zero | tr '\\0' a; printf 'é\\n'"
            }),
            requested_by: AgentId::new(),
        };
        let mut output = CapturedOutputStream::default();

        let result = executor
            .execute_streaming(
                &call,
                &ToolContext::new(dir.path().to_path_buf()),
                &mut output,
            )
            .await
            .expect("execute streaming");

        assert!(result.success);
        let streamed = output.stdout_chunks.join("");
        assert_eq!(streamed, result.output["stdout"].as_str().expect("stdout"));
        assert!(streamed.ends_with("é\n"));
        assert!(!streamed.contains('\u{fffd}'));
    }

    #[tokio::test]
    async fn shell_execute_streaming_drains_large_stderr_without_task_leak() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({
                "command": "i=0; while [ $i -lt 20000 ]; do printf 'err-line\\n' >&2; i=$((i+1)); done; printf 'done\\n'"
            }),
            requested_by: AgentId::new(),
        };
        let mut output = CapturedOutputStream::default();

        let result = timeout(
            Duration::from_secs(5),
            executor.execute_streaming(
                &call,
                &ToolContext::new(dir.path().to_path_buf()),
                &mut output,
            ),
        )
        .await
        .expect("streaming execution should not deadlock on stderr")
        .expect("execute streaming");

        assert!(result.success);
        assert_eq!(output.stdout_chunks, vec!["done\n"]);
        assert!(
            result.output["stderr"]
                .as_str()
                .expect("stderr")
                .contains("err-line")
        );
    }

    #[tokio::test]
    async fn shell_rejects_file_working_directory() {
        let dir = tempdir().expect("tempdir");
        let file = dir.path().join("not-dir");
        tokio::fs::write(&file, "not a directory")
            .await
            .expect("write file");

        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({ "command": "pwd" }),
            requested_by: AgentId::new(),
        };

        let result = executor.execute(&call, &ToolContext::new(file)).await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn shell_rejects_missing_command_argument() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({}),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await
            .expect("execute");

        assert!(!result.success);
        let error = result.error.expect("validation error");
        assert_eq!(error.kind, ToolErrorKind::Validation);
        assert!(error.message.contains("requires a string `command`"));
    }

    #[tokio::test]
    async fn shell_rejects_empty_command_argument() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({ "command": "" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await
            .expect("execute");

        assert!(!result.success);
        let error = result.error.expect("validation error");
        assert_eq!(error.kind, ToolErrorKind::Validation);
        assert!(error.message.contains("non-empty `command`"));
    }

    #[tokio::test]
    async fn shell_process_is_killed_when_execution_future_is_dropped() {
        let dir = tempdir().expect("tempdir");
        let marker = dir.path().join("marker");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({ "command": "sleep 1; printf done > marker" }),
            requested_by: AgentId::new(),
        };

        timeout(
            Duration::from_millis(50),
            executor.execute(&call, &ToolContext::new(dir.path().to_path_buf())),
        )
        .await
        .expect_err("execution future should be dropped by timeout");

        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(
            !marker.exists(),
            "timed-out shell command should not keep running after future drop"
        );
    }

    #[tokio::test]
    async fn shell_execution_can_be_cancelled_by_context() {
        let dir = tempdir().expect("tempdir");
        let marker = dir.path().join("cancel-marker");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({ "command": "sleep 1; printf done > cancel-marker" }),
            requested_by: AgentId::new(),
        };
        let (handle, cancellation) = ToolCancellation::new_pair();
        let context = ToolContext::new(dir.path().to_path_buf()).with_cancellation(cancellation);

        let execution = tokio::spawn(async move { executor.execute(&call, &context).await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        handle.cancel();

        let result = execution.await.expect("join").expect("execute");
        assert!(!result.success);
        assert_eq!(
            result.error.expect("cancelled error").kind,
            ToolErrorKind::Cancelled
        );

        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(
            !marker.exists(),
            "cancelled shell command should not keep running"
        );
    }

    #[tokio::test]
    async fn shell_streaming_execution_can_be_cancelled_by_context() {
        let dir = tempdir().expect("tempdir");
        let marker = dir.path().join("stream-cancel-marker");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({ "command": "printf 'started\\n'; sleep 1; printf done > stream-cancel-marker" }),
            requested_by: AgentId::new(),
        };
        let (handle, cancellation) = ToolCancellation::new_pair();
        let context = ToolContext::new(dir.path().to_path_buf()).with_cancellation(cancellation);

        let execution = tokio::spawn(async move {
            let mut output = CapturedOutputStream::default();
            let result = executor
                .execute_streaming(&call, &context, &mut output)
                .await?;
            Ok::<_, anyhow::Error>((result, output.stdout_chunks))
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        handle.cancel();

        let (result, chunks) = execution.await.expect("join").expect("execute streaming");
        assert!(!result.success);
        assert_eq!(
            result.error.expect("cancelled error").kind,
            ToolErrorKind::Cancelled
        );
        assert_eq!(chunks, vec!["started\n"]);

        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(
            !marker.exists(),
            "cancelled streaming shell command should not keep running"
        );
    }

    #[tokio::test]
    async fn filesystem_read_returns_file_content() {
        let dir = tempdir().expect("tempdir");
        let file = dir.path().join("note.txt");
        tokio::fs::write(&file, "hello").await.expect("write");

        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "filesystem".to_string(),
            arguments: json!({ "action": "read", "path": "note.txt" }),
            requested_by: AgentId::new(),
        };
        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await
            .expect("execute");

        assert!(result.success);
        assert_eq!(result.output["content"], "hello");
    }

    #[tokio::test]
    async fn filesystem_rejects_missing_required_arguments() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "filesystem".to_string(),
            arguments: json!({ "action": "list" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await
            .expect("execute");

        assert!(!result.success);
        let error = result.error.expect("validation error");
        assert_eq!(error.kind, ToolErrorKind::Validation);
        assert!(error.message.contains("requires a string `path`"));
    }

    #[tokio::test]
    async fn filesystem_rejects_empty_path_argument() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "filesystem".to_string(),
            arguments: json!({ "action": "list", "path": "" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await
            .expect("execute");

        assert!(!result.success);
        let error = result.error.expect("validation error");
        assert_eq!(error.kind, ToolErrorKind::Validation);
        assert!(error.message.contains("non-empty `path`"));
    }

    #[tokio::test]
    async fn filesystem_rejects_unsupported_action_before_path_resolution() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "filesystem".to_string(),
            arguments: json!({ "action": "write", "path": "../outside.txt" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await
            .expect("execute");

        assert!(!result.success);
        assert_eq!(result.output["action"], "write");
        let error = result.error.expect("validation error");
        assert_eq!(error.kind, ToolErrorKind::Validation);
        assert!(error.message.contains("unsupported filesystem action"));
    }

    #[tokio::test]
    async fn filesystem_rejects_paths_outside_working_dir() {
        let dir = tempdir().expect("tempdir");
        let outside = tempdir().expect("outside tempdir");
        let outside_file = outside.path().join("secret.txt");
        tokio::fs::write(&outside_file, "secret")
            .await
            .expect("write outside file");

        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "filesystem".to_string(),
            arguments: json!({ "action": "read", "path": "../secret.txt" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await;

        let result = result.expect("execute");
        assert!(!result.success);
        let error = result.error.expect("validation error");
        assert_eq!(error.kind, ToolErrorKind::Validation);
        assert!(error.message.contains("must stay within"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn filesystem_rejects_symlink_escape_from_working_dir() {
        let dir = tempdir().expect("tempdir");
        let outside = tempdir().expect("outside tempdir");
        let outside_file = outside.path().join("secret.txt");
        tokio::fs::write(&outside_file, "secret")
            .await
            .expect("write outside file");
        std::os::unix::fs::symlink(&outside_file, dir.path().join("secret-link")).expect("symlink");

        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "filesystem".to_string(),
            arguments: json!({ "action": "read", "path": "secret-link" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await;

        let result = result.expect("execute");
        assert!(!result.success);
        let error = result.error.expect("validation error");
        assert_eq!(error.kind, ToolErrorKind::Validation);
        assert!(error.message.contains("must stay within"));
    }

    #[tokio::test]
    async fn search_rejects_absolute_paths_outside_working_dir() {
        let dir = tempdir().expect("tempdir");
        let outside = tempdir().expect("outside tempdir");

        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "search".to_string(),
            arguments: json!({
                "pattern": "secret",
                "path": outside.path().to_string_lossy().to_string()
            }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await;

        let result = result.expect("execute");
        assert!(!result.success);
        let error = result.error.expect("validation error");
        assert_eq!(error.kind, ToolErrorKind::Validation);
        assert!(error.message.contains("must stay within"));
    }

    #[tokio::test]
    async fn search_treats_dash_prefixed_pattern_as_data() {
        let dir = tempdir().expect("tempdir");
        let file = dir.path().join("note.txt");
        tokio::fs::write(&file, "-needle\n")
            .await
            .expect("write file");

        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "search".to_string(),
            arguments: json!({ "pattern": "-needle", "path": "note.txt" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await
            .expect("execute");

        assert!(result.success);
        assert!(
            result.output["stdout"]
                .as_str()
                .expect("stdout")
                .contains("-needle")
        );
    }

    #[tokio::test]
    async fn search_rejects_missing_or_empty_pattern_argument() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;

        for arguments in [
            json!({ "path": "." }),
            json!({ "pattern": "", "path": "." }),
        ] {
            let call = ToolCall {
                id: ToolCallId::new(),
                tool_name: "search".to_string(),
                arguments,
                requested_by: AgentId::new(),
            };

            let result = executor
                .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
                .await
                .expect("execute");

            assert!(!result.success);
            assert_eq!(
                result.error.expect("validation error").kind,
                ToolErrorKind::Validation
            );
        }
    }

    #[tokio::test]
    async fn search_rejects_empty_path_argument() {
        let dir = tempdir().expect("tempdir");
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "search".to_string(),
            arguments: json!({ "pattern": "needle", "path": "" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await
            .expect("execute");

        assert!(!result.success);
        let error = result.error.expect("validation error");
        assert_eq!(error.kind, ToolErrorKind::Validation);
        assert!(error.message.contains("non-empty `path`"));
    }

    #[tokio::test]
    async fn search_reports_workspace_relative_paths() {
        let dir = tempdir().expect("tempdir");
        let content_dir = dir.path().join("content");
        tokio::fs::create_dir_all(&content_dir)
            .await
            .expect("content dir");
        tokio::fs::write(content_dir.join("sample.txt"), "needle value\n")
            .await
            .expect("write file");

        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "search".to_string(),
            arguments: json!({ "pattern": "needle", "path": "content" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(dir.path().to_path_buf()))
            .await
            .expect("execute");

        assert!(result.success);
        let stdout = result.output["stdout"].as_str().expect("stdout");
        assert!(stdout.contains("content/sample.txt"));
        assert!(!stdout.contains(dir.path().to_string_lossy().as_ref()));
    }

    #[tokio::test]
    async fn search_runs_from_canonical_working_directory() {
        let dir = tempdir().expect("tempdir");
        let workspace = dir.path().join("workspace");
        let link = dir.path().join("workspace-link");
        let content_dir = workspace.join("content");
        tokio::fs::create_dir_all(&content_dir)
            .await
            .expect("content dir");
        tokio::fs::write(content_dir.join("sample.txt"), "needle value\n")
            .await
            .expect("write file");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&workspace, &link).expect("workspace symlink");

        let working_dir = if cfg!(unix) { &link } else { &workspace };
        let executor = BasicToolExecutor;
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "search".to_string(),
            arguments: json!({ "pattern": "needle", "path": "content" }),
            requested_by: AgentId::new(),
        };

        let result = executor
            .execute(&call, &ToolContext::new(working_dir.to_path_buf()))
            .await
            .expect("execute");

        assert!(result.success);
        let stdout = result.output["stdout"].as_str().expect("stdout");
        assert!(stdout.contains("content/sample.txt"));
        assert!(!stdout.contains(workspace.to_string_lossy().as_ref()));
        assert!(!stdout.contains(link.to_string_lossy().as_ref()));
    }
}
