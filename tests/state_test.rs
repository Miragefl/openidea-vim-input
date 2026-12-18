//! 纯函数单元测试：上下文感知恢复判定、光标前字符提取与输入源相位归类
//! （验收条件 13、14 及 phase_of_source）。

use openidea_vim_input::state::{build_tooltip, char_before_caret, phase_of_source, should_restore_context_aware, Phase};

// ---- 验收 13：should_restore_context_aware ----

#[test]
fn ascii_before_caret_skips_restore() {
    // 光标前是 ASCII 字符：用户正在英文语境里打字，跳过恢复
    assert!(!should_restore_context_aware(Some('a')));
}

#[test]
fn non_ascii_before_caret_restores() {
    // 光标前是非 ASCII（中文）：恢复中文输入源
    assert!(should_restore_context_aware(Some('中')));
}

#[test]
fn no_char_before_caret_restores() {
    // 取不到光标前字符（行首等）：保守恢复
    assert!(should_restore_context_aware(None));
}

// ---- phase_of_source：按输入源 ID 归类实际相位 ----

#[test]
fn phase_of_source_classifies_by_prefix() {
    // Apple 键盘布局都是拉丁布局 → 英文
    assert_eq!(phase_of_source("com.apple.keylayout.ABC"), Phase::En);
    assert_eq!(phase_of_source("com.apple.keylayout.US"), Phase::En);
    // Apple 非拉丁布局（RussianWin 等）同样带 keylayout 前缀，也会被归为英文：
    // 已知限制——当前用户只启用 ABC，遇到非拉丁布局时状态栏可能显示 EN 但实际是俄文布局
    assert_eq!(phase_of_source("com.apple.keylayout.RussianWin"), Phase::En);
    // 中文 Input Mode 与第三方输入法（前缀不同）→ 中文
    assert_eq!(phase_of_source("com.apple.inputmethod.SCIM.ITABC"), Phase::Zh);
    assert_eq!(phase_of_source("com.tencent.inputmethod.wetype.pinyin"), Phase::Zh);
    assert_eq!(phase_of_source("com.sogou.inputmethod.sogou"), Phase::Zh);
}

// ---- 状态栏 tooltip：基础行是使用说明，输入源/错误行追加在后 ----

#[test]
fn build_tooltip_base_is_usage_description() {
    // 无任何附加信息时就是一行说明
    assert_eq!(
        build_tooltip(None, None).as_deref(),
        Some("Vim Input：显示上次 Vim 模式切换时的输入源；手动切换输入法不会更新")
    );
    // 带输入源与错误时：说明在前，附加行依次追加
    let full = build_tooltip(Some("com.apple.keylayout.ABC"), Some("helper 退出码 3: x")).unwrap();
    assert!(full.starts_with("Vim Input：显示上次 Vim 模式切换时的输入源"));
    assert!(full.contains("输入源: com.apple.keylayout.ABC"));
    assert!(full.contains("错误: helper 退出码 3: x"));
}

// ---- 验收 14：char_before_caret ----

#[test]
fn char_before_caret_basic() {
    // 偏移 1 指向 'b'，其前一个字符是 'a'
    assert_eq!(char_before_caret("abc", 1), Some('a'));
    // 偏移 3 = 文本末尾，前一个字符是 'c'
    assert_eq!(char_before_caret("abc", 3), Some('c'));
    // 行首：取不到
    assert_eq!(char_before_caret("abc", 0), None);
    // 越界：取不到
    assert_eq!(char_before_caret("abc", 4), None);
}

#[test]
fn char_before_caret_utf16_offsets() {
    // "中" 占 1 个 UTF-16 码元：偏移 2 指向 'b'，其前一个字符是 '中'
    assert_eq!(char_before_caret("a中b", 2), Some('中'));
    // 偏移 1 指向 '中'，其前一个字符是 'a'
    assert_eq!(char_before_caret("a中b", 1), Some('a'));
}

#[test]
fn char_before_caret_surrogate_pair() {
    // 😀 占 2 个 UTF-16 码元（代理对）：偏移 3 指向 'b'，其前一个字符是 😀
    assert_eq!(char_before_caret("a😀b", 3), Some('😀'));
    // 偏移 2 落在 😀 的代理对中间：视为取不到
    assert_eq!(char_before_caret("a😀b", 2), None);
    // 偏移 4 = 文本末尾
    assert_eq!(char_before_caret("a😀b", 4), Some('b'));
    // 偏移 5 越界
    assert_eq!(char_before_caret("a😀b", 5), None);
}
