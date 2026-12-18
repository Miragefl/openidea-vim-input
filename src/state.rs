//! 插件状态与设置的存取层。
//!
//! 插件实例空闲 5 分钟会被回收重建，所以所有必须跨实例存活的状态都走
//! [`openidea_plugin::host::storage`]，本模块集中定义 key、Phase 枚举、
//! 设置读取与两个纯函数（上下文感知判定、光标前字符提取）。

use openidea_plugin::host;

/// 切英前记录的输入源 ID（离开 insert/replace 时由 helper `english` 返回）。
pub const KEY_REMEMBERED: &str = "remembered";
/// 当前相位：`zh`（中文）/ `en`（英文）/ `off`（helper 不可用）。
pub const KEY_PHASE: &str = "phase";
/// 是否已发过「不可用」通知（`1` = 已发过，避免重复打扰；切换成功后清除，
/// 这样授权修好后又失败时会再次通知）。
pub const KEY_NOTIFIED: &str = "notified";
/// 最近一次 helper 错误摘要（状态栏 tooltip 用）。
pub const KEY_LAST_ERROR: &str = "lastError";
/// `toggle` 命令写入的启用覆盖值（`true`/`false`），优先于设置 `enabled`。
pub const KEY_ENABLED_OVERRIDE: &str = "enabledOverride";

/// 状态机相位，与 storage 里的 `phase` 字符串一一对应。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// 当前处于中文输入源（insert/replace，恢复成功后）。
    Zh,
    /// 当前处于英文输入源（normal/visual，切英成功后）。
    En,
    /// helper 不可用（未授权、报错等），需要用户介入。
    Off,
}

impl Phase {
    /// 从 storage 的字符串还原相位。
    pub fn parse(value: &str) -> Option<Phase> {
        match value {
            "zh" => Some(Phase::Zh),
            "en" => Some(Phase::En),
            "off" => Some(Phase::Off),
            _ => None,
        }
    }

    /// 写入 storage 用的字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Zh => "zh",
            Phase::En => "en",
            Phase::Off => "off",
        }
    }
}

/// 插件设置（`settings.schema.json` 里声明的五项），读取失败时取 schema 默认值。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// 总开关，默认 `true`。
    pub enabled: bool,
    /// 进入 insert/replace 时是否恢复输入源，默认 `true`。
    pub restore_in_insert: bool,
    /// 上下文感知恢复：光标前是 ASCII 时跳过恢复，默认 `false`。
    pub context_aware: bool,
    /// 指定英文输入源 ID；空串 = 自动（helper 内部优先 `com.apple.keylayout.ABC`）。
    pub english_source: String,
    /// 是否维护状态栏项，默认 `true`。
    pub status_bar: bool,
}

impl Settings {
    /// 从 host 设置读取全部字段；`host::setting*` 返回 `None`（未设置）时用 schema 默认值。
    pub fn load() -> Self {
        Settings {
            // 布尔设置解析失败（类型错）同样回落默认值
            enabled: host::setting_bool("enabled").unwrap_or(true),
            restore_in_insert: host::setting_bool("restoreInInsert").unwrap_or(true),
            context_aware: host::setting_bool("contextAware").unwrap_or(false),
            // 字符串设置由 SDK 解 JSON 引号；读不到视为空（自动选择）
            english_source: host::setting_string("englishSource").unwrap_or_default(),
            status_bar: host::setting_bool("statusBar").unwrap_or(true),
        }
    }
}

/// 判断插件当前是否启用：storage 覆盖值（`toggle` 写入）优先，其次设置 `enabled`。
pub fn is_enabled() -> bool {
    if let Some(override_) = host::storage::get(KEY_ENABLED_OVERRIDE).ok().flatten() {
        // 覆盖值与设置同为布尔字面量，解析失败视为未覆盖
        return override_.parse().unwrap_or(true);
    }
    host::setting_bool("enabled").unwrap_or(true)
}

/// 状态栏文本：关（禁用）/ 未启用（helper 不可用或尚未切换）/ EN / 中。
pub fn status_text(enabled: bool, phase: Option<Phase>) -> &'static str {
    if !enabled {
        return "关";
    }
    match phase {
        Some(Phase::Zh) => "中",
        Some(Phase::En) => "EN",
        // off 或尚未成功切换过：状态未知，按不可用显示
        Some(Phase::Off) | None => "未启用",
    }
}

/// 组装状态栏 tooltip：第一行是使用说明（初始文本与之一致），之后依次追加
/// remembered（当前记忆的输入源）与 lastError（有则显示）。
pub fn build_tooltip(remembered: Option<&str>, last_error: Option<&str>) -> Option<String> {
    let mut tooltip = String::from("Vim Input：显示上次 Vim 模式切换时的输入源；手动切换输入法不会更新");
    if let Some(source) = remembered.filter(|s| !s.is_empty()) {
        tooltip.push_str("\n输入源: ");
        tooltip.push_str(source);
    }
    if let Some(error) = last_error.filter(|s| !s.is_empty()) {
        tooltip.push_str("\n错误: ");
        tooltip.push_str(error);
    }
    Some(tooltip)
}

/// 按输入源 ID 归类实际相位：`com.apple.keylayout.*` 是 Apple 自带键盘布局，
/// 都是拉丁布局 → [`Phase::En`]；其余（中文 Input Mode、第三方输入法等前缀）
/// → [`Phase::Zh`]。空串不是合法 ID，调用方不得传入。
///
/// 已知限制：Apple 的非拉丁键盘布局（`com.apple.keylayout.RussianWin`、
/// `com.apple.keylayout.Arabic` 等）同样带该前缀，会被归为 En——当前用户仅
/// 启用 ABC，此场景实际不会出现；若将来启用非拉丁布局需改为按布局类型过滤。
pub fn phase_of_source(id: &str) -> Phase {
    if id.starts_with("com.apple.keylayout.") {
        Phase::En
    } else {
        Phase::Zh
    }
}

/// 上下文感知恢复判定：光标前一个字符是 ASCII 时不恢复（用户正在英文语境打字）。
///
/// 参数是光标前的字符；`None`（行首、取不到编辑器等）保守恢复。
pub fn should_restore_context_aware(text_before_caret: Option<char>) -> bool {
    match text_before_caret {
        // ASCII（码点 < 0x80）：跳过恢复
        Some(c) => c as u32 >= 0x80,
        // 取不到字符：保守恢复
        None => true,
    }
}

/// 取文档中 UTF-16 偏移 `caret_utf16_offset` 前一个 Unicode 标量。
///
/// 编辑器的位置以 UTF-16 码元计（与 LSP 一致），这里先换算成字符索引再取前一个
/// char。行首（偏移 0）、落在代理对中间、越界时返回 `None`。
pub fn char_before_caret(text: &str, caret_utf16_offset: usize) -> Option<char> {
    // 逐字符累计 UTF-16 长度，找到偏移恰好落在哪个 char 的起点
    let mut u16_count = 0usize;
    for (idx, ch) in text.char_indices() {
        if u16_count == caret_utf16_offset {
            // 光标停在 ch 之前：前一个字符是 idx 之前的最后一个 char（行首则 None）
            return text[..idx].chars().next_back();
        }
        u16_count += ch.len_utf16();
        // 提前超过目标偏移说明光标落在该 char 的代理对中间：视为取不到
        if u16_count > caret_utf16_offset {
            return None;
        }
    }
    // 循环结束且偏移正好等于总长：光标在文本末尾，取最后一个 char
    if u16_count == caret_utf16_offset {
        text.chars().next_back()
    } else {
        None
    }
}
