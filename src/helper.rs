//! helper 可执行文件的调用抽象。
//!
//! helper 是插件自带的 Swift 程序（`dist/openidea-vim-input`），通过
//! `host::run_command`（API 1.3，`process:openidea-vim-input` 授权）调用，
//! 契约：`read` / `english [--target <id>]` / `select <id>`。生产环境用
//! [`HostHelperRunner`]，测试注入 [`FakeHelperRunner`]。

use openidea_plugin::{host, Error, Project};

#[cfg(not(target_arch = "wasm32"))]
use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::VecDeque;

/// helper 的成功输出。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperOutput {
    /// helper 打到 stdout 的内容（`english` 返回切换前的输入源 ID，其余为空）。
    pub stdout: String,
    /// helper 打到 stderr 的内容：成功时一般为空，非空说明有复核提示等值得记日志的信息。
    pub stderr: String,
}

/// helper 调用失败的原因，覆盖三条路径：未授权 / 退出码非 0 / 其它 host 错误。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperError {
    /// `process:openidea-vim-input` 能力未授权（SDK `Error::Denied`）。
    Denied(String),
    /// helper 跑了但退出码非 0；`stderr` 是给用户看的错误信息。
    Failed { code: i32, stderr: String },
    /// 程序找不到等其它 host 错误。
    Other(String),
}

impl HelperError {
    /// 生成给通知正文与 `lastError` 的一句话摘要。
    pub fn summary(&self) -> String {
        match self {
            HelperError::Denied(cap) => format!("helper 未授权（{cap}）"),
            HelperError::Failed { code, stderr } => format!("helper 退出码 {code}: {stderr}"),
            HelperError::Other(msg) => format!("helper 无法运行: {msg}"),
        }
    }

    /// 生成按错误变体定制的指引文案：告诉用户下一步怎么修。
    ///
    /// `Failed` 按 helper 的退出码细分（3 = 目标源未启用，4 = TIS 不可用，
    /// -1 = 被信号终止），其余退出码没有专门文案，落到通用描述。
    pub fn guidance(&self) -> String {
        match self {
            // 授权缺失：指引到插件权限页并选择 helper 可执行文件
            HelperError::Denied(_) => "请在 Settings › Plugins 为 Vim Input 授权 process:openidea-vim-input，并选择 helper 可执行文件（dist/openidea-vim-input）".into(),
            HelperError::Failed { code: 3, .. } => "目标输入源未启用：检查设置 englishSource，或在 系统设置 › 键盘 › 输入法 里启用 ABC".into(),
            // TIS 不可用通常出现在非 macOS 环境或远程项目
            HelperError::Failed { code: 4, .. } => "helper 无法访问 macOS 输入源（TIS 不可用）；非 macOS 或远程项目上不可用".into(),
            // status 为 None（被信号杀死）时生产实现用 -1 占位
            HelperError::Failed { code: -1, .. } => "helper 进程被终止".into(),
            HelperError::Failed { code, .. } => format!("helper 异常退出（退出码 {code}）"),
            // 程序找不到等：多半没构建或没在权限页选择可执行文件
            HelperError::Other(_) => "找不到或无法运行 helper：执行 scripts/build-helper.sh，并在 Settings › Plugins 为 process:openidea-vim-input 选择 dist/openidea-vim-input".into(),
        }
    }
}

/// helper 调用抽象：生产实现包 `host::run_command`，测试用假实现记录 argv。
pub trait HelperRunner: 'static {
    /// 以给定 argv 运行 helper；成功返回 stdout。
    ///
    /// `project` 是调用上下文的项目：传入时进程在受信任项目根目录运行
    /// （`None` 则在插件数据目录）。
    fn run(&self, project: Option<&Project>, args: &[&str]) -> Result<HelperOutput, HelperError>;
}

/// 生产实现：经 `host::run_command` 调用 helper（程序名即授权名）。
pub struct HostHelperRunner;

impl HelperRunner for HostHelperRunner {
    fn run(&self, project: Option<&Project>, args: &[&str]) -> Result<HelperOutput, HelperError> {
        // 项目原样传给 host：有项目时进程在项目根目录运行
        let cmd = host::Command::new("openidea-vim-input").args(args);
        match host::run_command(&cmd, project, None) {
            Ok(out) => match out.status {
                // 退出码 0 才算成功，stdout 承载契约约定的内容；stderr 一并带出（成功提示记日志用）
                Some(0) => Ok(HelperOutput { stdout: out.stdout, stderr: out.stderr }),
                // 非 0：把 stderr 原样带回（错误处理会展示给用户）
                Some(code) => Err(HelperError::Failed { code, stderr: out.stderr }),
                // status None = 被信号杀死：按非 0 处理，code 用 -1 占位
                None => Err(HelperError::Failed { code: -1, stderr: out.stderr }),
            },
            // Denied 单列：走「未授权」通知文案；其余 SDK 错误（程序找不到等）归 Other
            Err(Error::Denied(cap)) => Err(HelperError::Denied(cap)),
            Err(e) => Err(HelperError::Other(e.to_string())),
        }
    }
}

/// 测试假实现：记录每次 argv，按脚本顺序应答。
///
/// 只在 host 目标（`cargo test`）编译；脚本耗尽时 panic，说明测试没给足应答。
#[cfg(not(target_arch = "wasm32"))]
pub struct FakeHelperRunner {
    calls: RefCell<Vec<Vec<String>>>,
    script: RefCell<VecDeque<Result<HelperOutput, HelperError>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl FakeHelperRunner {
    /// 用一列应答构造；每次 `run` 依次取用一条。
    pub fn new(script: Vec<Result<HelperOutput, HelperError>>) -> Self {
        FakeHelperRunner {
            calls: RefCell::new(Vec::new()),
            script: RefCell::new(script.into()),
        }
    }

    /// 到目前为止收到过的 argv（每次调用一条，便于断言）。
    pub fn calls(&self) -> Vec<Vec<String>> {
        self.calls.borrow().clone()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl HelperRunner for FakeHelperRunner {
    fn run(&self, _project: Option<&Project>, args: &[&str]) -> Result<HelperOutput, HelperError> {
        // 项目与行为无关，忽略；只记录 argv（断言用），再按脚本应答
        self.calls.borrow_mut().push(args.iter().map(|s| s.to_string()).collect());
        self.script
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| panic!("FakeHelperRunner: 脚本耗尽，argv={args:?}"))
    }
}
