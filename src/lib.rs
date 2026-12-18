//! `viscum.vim-input`：Vim 模式切换时自动切换 macOS 输入源。
//!
//! 离开 insert/replace（normal/visual）切到英文输入源并记住原输入源；
//! 回到 insert/replace 时恢复。helper 调用失败时降级：状态栏显示「未启用」
//! 并在首次失败时发一次带「打开权限设置」按钮的警告通知。
//!
//! 实例空闲 5 分钟会被回收重建，状态全部存 `host::storage`（见 [`state`]）。

pub mod helper;
pub mod state;

use std::rc::Rc;

use openidea_plugin::{Context, Error, Event, EventKind, Invocation, LogLevel, NotificationAction, NotificationLevel, Plugin, StatusItem};
use openidea_plugin::{host, register_plugin};

use helper::{HelperError, HelperRunner, HostHelperRunner};
use state::{KEY_ENABLED_OVERRIDE, KEY_LAST_ERROR, KEY_NOTIFIED, KEY_PHASE, KEY_REMEMBERED, Phase, Settings};

/// `input-mode-changed` 事件的 kind（SDK 无专用 Event 变体，走 `Event::Other`）。
const INPUT_MODE_KIND: &str = "input-mode-changed";
/// 状态栏项 id（与 plugin.toml 的 `[[contributes.statusBar]]` 一致）。
const STATUS_ID: &str = "vim-input";

/// helper 成功但 stderr 非空时记一条 Info 日志（如复核提示），便于真机排查。
///
/// stderr 为空（正常路径）不产生任何日志。
/// - `subcommand`: helper 子命令名（read / english / select），用于定位调用点
/// - `stderr`: helper 打到 stderr 的原始内容
fn log_helper_stderr(subcommand: &str, stderr: &str) {
    let trimmed = stderr.trim();
    if !trimmed.is_empty() {
        host::log(LogLevel::Info, &format!("helper {subcommand} stderr: {trimmed}"));
    }
}

/// `input-mode-changed` 的 JSON 载荷：`{path, mode, sub}`。
#[derive(serde::Deserialize)]
struct InputModePayload {
    /// 发生切换的文件路径（本插件不使用：切换判定只看 mode 与光标上下文）。
    #[allow(dead_code)]
    path: String,
    /// Vim 模式：`insert` / `replace` / `normal` / `visual`，未知值忽略。
    mode: String,
    /// visual 的子模式（`linewise` / `blockwise`），不影响行为。
    #[serde(default)]
    #[allow(dead_code)]
    sub: Option<String>,
}

pub struct VimInput {
    /// helper 调用通道：默认 `HostHelperRunner`，测试注入 `FakeHelperRunner`。
    helper: Rc<dyn HelperRunner>,
}

impl Default for VimInput {
    fn default() -> Self {
        Self::with_helper(Rc::new(HostHelperRunner))
    }
}

impl VimInput {
    /// 用指定的 helper 通道构造（测试注入假实现用）。
    pub fn with_helper(helper: Rc<dyn HelperRunner>) -> Self {
        Self { helper }
    }

    /// 切英分支：调 helper `english`，`englishSource` 非空时追加 `--target`。
    ///
    /// 成功后把 stdout（切换前的输入源 ID，trim 后非空才写）记进 `remembered`、
    /// phase 置 `en` 并清掉上次的 `lastError`；失败走 [`Self::report_failure`]。
    fn switch_to_english(&self, ctx: &Invocation, settings: &Settings) {
        // 组装 argv：指定了英文源就显式传给 helper，否则让 helper 自动选择
        let mut args: Vec<&str> = vec!["english"];
        if !settings.english_source.is_empty() {
            args.push("--target");
            args.push(&settings.english_source);
        }
        match self.helper.run(ctx.project().as_ref(), &args) {
            Ok(out) => {
                // 切换前的输入源 ID 即 stdout；空串（helper 没报上来）不覆盖旧值
                let remembered = out.stdout.trim();
                if !remembered.is_empty() {
                    let _ = host::storage::set(KEY_REMEMBERED, remembered);
                }
                // 成功但带 stderr：多半是复核提示，记日志便于真机排查
                log_helper_stderr("english", &out.stderr);
                self.finish_phase(Phase::En);
            }
            Err(err) => self.report_failure(&err),
        }
    }

    /// 恢复分支：insert/replace 时先读当前输入源，再决定是否真的切换。
    ///
    /// 流程：helper `read` 取当前源（失败或空输出按不可用处理）→ 判定是否需要
    /// 恢复（`restoreInInsert` 开、`remembered` 非空、上下文感知放行）→ 当前源
    /// 与 `remembered` 不同才 `select`。phase 始终按实际输入源归类（见
    /// [`state::phase_of_source`]），状态栏不再显示与实际不符的逻辑相位；
    /// 无需切换时同样走成功收尾（清 lastError / notified）。
    fn restore_in_insert(&self, ctx: &Invocation, settings: &Settings) {
        // 先读当前输入源：是否切换与 phase 都以它为准
        let current = match self.helper.run(ctx.project().as_ref(), &["read"]) {
            Ok(out) => {
                let id = out.stdout.trim().to_string();
                // 成功但带 stderr：记日志便于真机排查复核提示
                log_helper_stderr("read", &out.stderr);
                // 空 stdout：helper 没报上有效源 ID，与失败同样处理
                if id.is_empty() {
                    self.report_failure(&HelperError::Other("helper read 返回空输出".into()));
                    return;
                }
                id
            }
            Err(err) => {
                self.report_failure(&err);
                return;
            }
        };
        let remembered = host::storage::get(KEY_REMEMBERED).ok().flatten().unwrap_or_default();
        // 是否需要恢复：设置开着、有源可恢复、上下文感知放行
        // （contextAware 关闭时不读编辑器，短路跳过）
        let wants_restore = settings.restore_in_insert
            && !remembered.is_empty()
            && (!settings.context_aware
                || state::should_restore_context_aware(self.char_before_caret_from_editor(ctx)));
        if wants_restore && current != remembered {
            // 当前源确实不是要恢复的源：执行切换，phase 按恢复后的目标源归类
            match self.helper.run(ctx.project().as_ref(), &["select", &remembered]) {
                Ok(out) => {
                    // 成功但带 stderr：记日志便于真机排查复核提示
                    log_helper_stderr("select", &out.stderr);
                    self.finish_phase(state::phase_of_source(&remembered));
                }
                Err(err) => self.report_failure(&err),
            }
            return;
        }
        // 无需切换（设置关、无 remembered、上下文感知跳过或已在目标源）：
        // phase 仍按实际输入源刷新，走成功收尾清掉旧错误与通知标记
        self.finish_phase(state::phase_of_source(&current));
    }

    /// 从调用上下文的编辑器取光标前一个字符；取不到返回 `None`。
    ///
    /// 需要聚焦编辑器与 `editor.read` 授权；无编辑器、读取失败、无选区都按
    /// 取不到处理（上下文感知判定对 `None` 保守恢复）。
    fn char_before_caret_from_editor(&self, ctx: &Invocation) -> Option<char> {
        let editor = ctx.editor()?;
        let doc = editor.document().ok()?;
        let selections = editor.selections().ok()?;
        // 多选区时按第一个（主选区）判定
        let first = selections.first()?;
        let offset = utf16_offset(&doc.text, first.start.line, first.start.character)?;
        state::char_before_caret(&doc.text, offset)
    }

    /// 切换成功后的公共收尾：写 phase、清掉上一次的 `lastError`，并清除
    /// 「已通知」标记——授权修好后将来再失败时能重新收到通知。
    fn finish_phase(&self, phase: Phase) {
        let _ = host::storage::set(KEY_PHASE, phase.as_str());
        // 成功即恢复可用，旧错误不再展示
        let _ = host::storage::delete(KEY_LAST_ERROR);
        // 重置一次性通知标记：下一次失败（比如授权被撤销）应再次提醒
        let _ = host::storage::delete(KEY_NOTIFIED);
    }

    /// 失败收尾：phase 置 `off`、记 `lastError`；`notified` 未标记时发一次带
    /// 「打开权限设置」按钮的警告通知（正文 = 摘要 + 分变体指引），通知写
    /// 入成功才标记——直到任一成功收尾清除 `notified` 为止不再重复打扰。
    fn report_failure(&self, err: &HelperError) {
        let summary = err.summary();
        let _ = host::storage::set(KEY_PHASE, Phase::Off.as_str());
        let _ = host::storage::set(KEY_LAST_ERROR, &summary);
        // 已通知过就静默降级（状态栏仍有错误提示）
        let notified = host::storage::get(KEY_NOTIFIED).ok().flatten();
        if notified.is_none() {
            // 正文第二行按错误变体给出对应的修复指引
            let body = format!("{summary}\n{}", err.guidance());
            // 只有通知真正送达才写标记：通知本身失败时下次失败要重试通知
            if host::notify_with_actions(
                NotificationLevel::Warning,
                "Vim Input 未生效",
                &body,
                &[NotificationAction::new("打开权限设置", "open-permissions")],
            )
            .is_ok()
            {
                let _ = host::storage::set(KEY_NOTIFIED, "1");
            }
        }
    }

    /// 刷新状态栏：文本按启用状态与 phase，tooltip 带上 remembered 与
    /// lastError（有则显示）。`statusBar=false` 时移除已存在的项（设置切回
    /// true 后的下一次更新会重新设置）。
    fn update_status_bar(&self) {
        let settings = Settings::load();
        if !settings.status_bar {
            // 关闭状态栏：移除项而不是留着旧内容
            host::remove_status_item(STATUS_ID);
            return;
        }
        let enabled = state::is_enabled();
        let phase = host::storage::get(KEY_PHASE).ok().flatten().and_then(|s| Phase::parse(&s));
        let item = StatusItem {
            text: state::status_text(enabled, phase).to_string(),
            tooltip: state::build_tooltip(
                host::storage::get(KEY_REMEMBERED).ok().flatten().as_deref(),
                host::storage::get(KEY_LAST_ERROR).ok().flatten().as_deref(),
            ),
            // 点击状态栏项切换启用
            command: Some("toggle".into()),
        };
        host::set_status_item(STATUS_ID, &item);
    }

    /// 执行一条切换动作（事件分支与等价命令共用），完成后刷新状态栏。
    fn run_mode_action(&mut self, mode: &str, ctx: &Invocation) {
        let settings = Settings::load();
        match mode {
            // 进入插入类模式：恢复原输入源
            "insert" | "replace" => self.restore_in_insert(ctx, &settings),
            // 离开插入类模式：切到英文源
            "normal" | "visual" => self.switch_to_english(ctx, &settings),
            // 未知 mode 忽略，不调 helper
            _ => return,
        }
        self.update_status_bar();
    }
}

impl Plugin for VimInput {
    /// 订阅输入模式事件；失败让 activation 报错（清单已声明 `events.input`）。
    fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {
        host::subscribe(EventKind::InputModeChanged)
    }

    /// 处理一批事件：只取最后一条 `input-mode-changed`（批次内 last wins）。
    fn handle_events(&mut self, events: &[Event], ctx: &Invocation) {
        // 倒序找第一条（即最后一条）匹配 kind 的事件
        let last = events.iter().rev().find_map(|e| match e {
            Event::Other { kind, data } if kind == INPUT_MODE_KIND => Some(data),
            _ => None,
        });
        let Some(data) = last else { return };
        // 非 JSON / 缺 mode 的载荷视作未知事件，忽略
        let Some(payload) = serde_json::from_str::<InputModePayload>(data).ok() else { return };
        // 总开关关闭：只把状态栏标成「关」，不调 helper
        if !state::is_enabled() {
            self.update_status_bar();
            return;
        }
        self.run_mode_action(&payload.mode, ctx);
    }

    /// 命令分发：toggle / switch-english / restore / open-permissions。
    fn run_command(&mut self, id: &str, ctx: &Invocation, _arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            // 翻转启用：不改设置，写 storage 覆盖值（is_enabled 优先读它）
            "toggle" => {
                let current = state::is_enabled();
                let override_value = if current { "false" } else { "true" };
                let _ = host::storage::set(KEY_ENABLED_OVERRIDE, override_value);
                self.update_status_bar();
                Ok(None)
            }
            // 等价于一条 normal 事件：切英
            "switch-english" => {
                self.run_mode_action("normal", ctx);
                Ok(None)
            }
            // 等价于一条 insert 事件：恢复
            "restore" => {
                self.run_mode_action("insert", ctx);
                Ok(None)
            }
            // 打开权限设置页（API 1.19）：通知按钮与命令面板共用入口
            "open-permissions" => {
                host::open_permissions()?;
                Ok(None)
            }
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }
}

register_plugin!(VimInput);

/// 把编辑器的 `(line, character)` UTF-16 坐标换算成整篇文本的 UTF-16 偏移。
///
/// 行号越界返回 `None`；列落在代理对中间返回 `None`；列恰在行尾或行尾之后
/// 按「贴行尾」处理（编辑器允许光标停在行尾）。
fn utf16_offset(text: &str, line: u32, character: u32) -> Option<usize> {
    let mut offset = 0usize;
    // 逐行累计 UTF-16 长度（split_inclusive 保留行尾换行符）
    for (idx, line_text) in text.split_inclusive('\n').enumerate() {
        if idx == line as usize {
            // 在目标行内按 UTF-16 列数推进；落在某字符的代理对中间视为无效
            let mut col_offset = 0usize;
            let mut u16_left = character as usize;
            for ch in line_text.chars() {
                if u16_left == 0 {
                    break;
                }
                if ch.len_utf16() > u16_left {
                    return None;
                }
                col_offset += ch.len_utf16();
                u16_left -= ch.len_utf16();
            }
            return Some(offset + col_offset);
        }
        offset += line_text.chars().map(char::len_utf16).sum::<usize>();
    }
    // 行号超出文档行数
    None
}

// utf16_offset 的边界单元测试（私有函数，只在 crate 内测）
#[cfg(test)]
mod tests {
    use super::utf16_offset;

    #[test]
    fn utf16_offset_line_out_of_range_is_none() {
        // 文档只有一行，行号 5 越界
        assert_eq!(utf16_offset("ab", 5, 0), None);
    }

    #[test]
    fn utf16_offset_inside_surrogate_pair_is_none() {
        // "a😀b"：😀 占 UTF-16 偏移 1..3，col 2 落在代理对中间
        assert_eq!(utf16_offset("a😀b", 0, 2), None);
    }

    #[test]
    fn utf16_offset_past_end_of_line_clamps() {
        // 列超出行尾：按「贴行尾」处理，返回行尾偏移
        assert_eq!(utf16_offset("ab", 0, 99), Some(2));
        // 多行文档：贴的是目标行的行尾，不是文档末尾
        assert_eq!(utf16_offset("ab\ncd", 0, 99), Some(3));
        assert_eq!(utf16_offset("ab\ncd", 1, 99), Some(5));
    }
}
