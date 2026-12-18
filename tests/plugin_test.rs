//! 集成测试：用 SDK 的 MockHost 驱动 VimInput 状态机（验收条件 1–12 与命令识别）。
//!
//! helper 一律用 `FakeHelperRunner` 注入（记录每次 argv、按脚本应答），
//! storage / 状态栏 / 通知的断言走 MockHost 快照；`HostHelperRunner` 的
//! 真实包装另有单独测试。
//!
//! 整个文件只在 host 目标编译：MockHost 与 FakeHelperRunner 都不是 wasm
//! API，wasm32 下 `clippy --all-targets` 会把本文件当空 crate 跳过。
#![cfg(not(target_arch = "wasm32"))]

use std::rc::Rc;

use openidea_plugin::{Error, Event, EventKind, LogLevel, ProcessOutput, Plugin};
use openidea_plugin::mock::MockHost;
use openidea_vim_input::helper::{FakeHelperRunner, HelperError, HelperOutput, HelperRunner, HostHelperRunner};
use openidea_vim_input::VimInput;

/// 微信输入法的拼音源（验收用例里的中文输入源）。
const WETYPE: &str = "com.tencent.inputmethod.wetype.pinyin";
/// macOS 自带英文源（设置 englishSource 时用）。
const ABC: &str = "com.apple.keylayout.ABC";

/// 构造一条成功的 helper 应答。
fn ok(stdout: &str) -> Result<HelperOutput, HelperError> {
    Ok(HelperOutput { stdout: stdout.into(), stderr: String::new() })
}

/// 构造一条带 stderr 提示的成功应答（复核提示场景）。
fn ok_with_stderr(stdout: &str, stderr: &str) -> Result<HelperOutput, HelperError> {
    Ok(HelperOutput { stdout: stdout.into(), stderr: stderr.into() })
}

/// 构造 `input-mode-changed` 事件（SDK 无专用变体，走 `Event::Other`）。
fn mode_event(mode: &str) -> Event {
    Event::Other {
        kind: "input-mode-changed".into(),
        data: format!(r#"{{"path":"/project/a.rs","mode":"{mode}"}}"#),
    }
}

/// 构造带 `sub` 的 `input-mode-changed` 事件（visual 的 linewise/blockwise）。
fn mode_event_with_sub(mode: &str, sub: &str) -> Event {
    Event::Other {
        kind: "input-mode-changed".into(),
        data: format!(r#"{{"path":"/project/a.rs","mode":"{mode}","sub":"{sub}"}}"#),
    }
}

/// 读 storage 里某个 key 的值。
fn stored(mock: &MockHost, key: &str) -> Option<String> {
    mock.storage().get(key).cloned()
}

// ---- 验收 1：normal 事件切英 ----

#[test]
fn normal_event_switches_to_english() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    // helper 收到 ["english"]；remembered 记下切走前的源；phase = en
    assert_eq!(fake.calls(), vec![vec!["english".to_string()]]);
    assert_eq!(stored(&mock, "remembered").as_deref(), Some(WETYPE));
    assert_eq!(stored(&mock, "phase").as_deref(), Some("en"));
}

// ---- 验收 2：visual + sub 同样切英 ----

#[test]
fn visual_with_sub_switches_to_english() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(ABC), ok(ABC)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event_with_sub("visual", "linewise")], &mock.invocation());
    plugin.handle_events(&[mode_event_with_sub("visual", "blockwise")], &mock.invocation());
    // 两种 sub 都只发裸的 english
    assert_eq!(fake.calls(), vec![vec!["english".to_string()], vec!["english".to_string()]]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("en"));
}

// ---- 验收 2：insert 事件先 read 再恢复 ----

#[test]
fn insert_event_restores_remembered_source() {
    let mock = MockHost::install();
    // 第一轮 normal 记下微信输入法；第二轮 insert：read 到 ABC ≠ remembered → select 恢复
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    // read 在前，select 在后
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("zh"));
    assert_eq!(mock.status_items()["vim-input"].text, "中");
}

// ---- 验收 1：英文源下离开 insert（remembered=ABC），回到 insert 不做无意义切换 ----

#[test]
fn insert_when_current_equals_remembered_skips_select_and_shows_en() {
    let mock = MockHost::install();
    // 用户 insert 时就在 ABC：english 是 no-op，helper 报告切换前源为 ABC
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(ABC), ok(ABC)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    // 第二轮只 read：当前已是 remembered，无需 select
    assert_eq!(fake.calls(), vec![
        vec!["english".to_string()],
        vec!["read".to_string()],
    ]);
    // phase 按实际输入源归类：ABC 是键盘布局 → EN
    assert_eq!(stored(&mock, "phase").as_deref(), Some("en"));
    assert_eq!(mock.status_items()["vim-input"].text, "EN");
}

// ---- 验收 3：remembered 为空时只 read（用户可能手动切了源）----

#[test]
fn insert_event_without_remembered_only_reads() {
    let mock = MockHost::install();
    // 无 remembered（从未切英）：只 read 当前源，不 select；read 到微信输入法 → 「中」
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls(), vec![vec!["read".to_string()]]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("zh"));
    assert_eq!(mock.status_items()["vim-input"].text, "中");
}

// ---- 原「remembered == englishSource 跳过」特判已并入 current != remembered 判定 ----

#[test]
fn insert_event_skips_select_when_current_equals_remembered() {
    let mock = MockHost::install();
    mock.set_setting("englishSource", &format!("\"{ABC}\""));
    // 预置：normal 切英记下 ABC（helper no-op，报告切换前源 ABC）
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(ABC), ok(ABC)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    // insert 只 read：current == remembered，无需 select；phase 按实际源（ABC）= EN
    assert_eq!(fake.calls(), vec![
        vec!["english".to_string(), "--target".to_string(), ABC.to_string()],
        vec!["read".to_string()],
    ]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("en"));
}

// ---- 验收 6：englishSource 非空时追加 --target ----

#[test]
fn english_target_setting_adds_flag() {
    let mock = MockHost::install();
    mock.set_setting("englishSource", &format!("\"{ABC}\""));
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(fake.calls(), vec![vec![
        "english".to_string(),
        "--target".to_string(),
        ABC.to_string(),
    ]]);
}

// ---- 验收 7：批次 last wins ----

#[test]
fn batch_last_wins_switches_to_english() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // insert 在前、normal 在后：只执行切英一次
    plugin.handle_events(&[mode_event("insert"), mode_event("normal")], &mock.invocation());
    assert_eq!(fake.calls(), vec![vec!["english".to_string()]]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("en"));
}

#[test]
fn batch_last_wins_applies_insert() {
    let mock = MockHost::install();
    // 预置 remembered = WETYPE，然后 [normal, insert]：批次内只执行 insert 的 read 一次
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("normal"), mode_event("insert")], &mock.invocation());
    // insert 只 read：current == remembered，无需 select；phase 按实际源仍归为中文
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls().len(), 2);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("zh"));
}

// ---- 验收 8：enabled=false 不调 helper，状态栏「关」----

#[test]
fn disabled_skips_helper_and_shows_off() {
    let mock = MockHost::install();
    mock.set_setting("enabled", "false");
    let fake = Rc::new(FakeHelperRunner::new(vec![]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert!(fake.calls().is_empty());
    let item = &mock.status_items()["vim-input"];
    assert_eq!(item.text, "关");
}

// ---- 验收 4：restoreInInsert=false 时 insert 不 select，但仍 read 上报实际源 ----

#[test]
fn restore_disabled_reads_current_and_skips_select() {
    let mock = MockHost::install();
    mock.set_setting("restoreInInsert", "false");
    // 预置 remembered；insert 时 read 到 ABC，设置关闭 → 不 select，phase 按实际源显示 EN
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls(), vec![
        vec!["english".to_string()],
        vec!["read".to_string()],
    ]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("en"));
    assert_eq!(mock.status_items()["vim-input"].text, "EN");
}

// ---- 验收 10：helper 退出码非 0 → off + 仅一次通知 ----

#[test]
fn helper_failure_notifies_once() {
    let mock = MockHost::install();
    let err = || Err(HelperError::Failed { code: 3, stderr: "target source not found".into() });
    let fake = Rc::new(FakeHelperRunner::new(vec![err(), err()]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    // phase = off、notified = 1、lastError 带上 stderr
    assert_eq!(stored(&mock, "phase").as_deref(), Some("off"));
    assert_eq!(stored(&mock, "notified").as_deref(), Some("1"));
    assert!(stored(&mock, "lastError").unwrap().contains("target source not found"));
    // 恰好一条通知，含「打开权限设置」动作与授权提示
    let notes = mock.notifications_with_actions();
    assert_eq!(notes.len(), 1);
    let actions = &notes[0].actions;
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].label, "打开权限设置");
    assert_eq!(actions[0].command, "open-permissions");
    assert!(notes[0].notification.body.contains("target source not found"));
    // 正文第二行按变体给指引：退出码 3 → englishSource / 系统设置
    assert!(notes[0].notification.body.contains("englishSource"));
    // 再次失败不再发第二条通知
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(mock.notifications_with_actions().len(), 1);
}

// ---- 验收 11：helper Denied → 同失败路径 ----

#[test]
fn denied_helper_notifies_once() {
    let mock = MockHost::install();
    let err = || Err(HelperError::Denied("process:openidea-vim-input".into()));
    let fake = Rc::new(FakeHelperRunner::new(vec![err(), err()]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(stored(&mock, "phase").as_deref(), Some("off"));
    assert_eq!(stored(&mock, "notified").as_deref(), Some("1"));
    assert_eq!(mock.notifications_with_actions().len(), 1);
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(mock.notifications_with_actions().len(), 1);
}

// ---- 验收 6：insert 时 read 退出码非 0 → 失败路径（off + 仅一次通知）----

#[test]
fn read_failure_reports_off_and_notifies_once() {
    let mock = MockHost::install();
    let err = || Err(HelperError::Failed { code: 4, stderr: "read failed".into() });
    let fake = Rc::new(FakeHelperRunner::new(vec![err(), err()]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(stored(&mock, "phase").as_deref(), Some("off"));
    assert_eq!(mock.notifications_with_actions().len(), 1);
    // 再次失败不重复通知
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(mock.notifications_with_actions().len(), 1);
}

// ---- 验收 7：read 空输出 = helper 没报上有效源，按失败处理 ----

#[test]
fn read_empty_stdout_treated_as_failure() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    // 空输出归为 Other：走同一条失败路径
    assert_eq!(stored(&mock, "phase").as_deref(), Some("off"));
    let notes = mock.notifications_with_actions();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].notification.body.contains("helper 无法运行"));
    assert!(stored(&mock, "lastError").unwrap().contains("helper 无法运行"));
}

// ---- 验收 12：insert 成功收尾（含无需 select 的情形）清空 lastError ----

#[test]
fn successful_insert_clears_last_error() {
    let mock = MockHost::install();
    let err = Err(HelperError::Failed { code: 3, stderr: "boom".into() });
    // 切英成功 → insert read 失败（写 lastError）→ insert read 成功（current==remembered，
    // 无需 select，但仍走成功收尾清掉 lastError）
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), err, ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert!(stored(&mock, "lastError").is_some());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    // phase 按实际源（WETYPE = 中文输入法）归为 zh
    assert_eq!(stored(&mock, "phase").as_deref(), Some("zh"));
    assert_eq!(stored(&mock, "lastError"), None);
}

// ---- 设计补充：未知 mode / 非 JSON 载荷忽略 ----

#[test]
fn unknown_mode_is_ignored() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("terminal")], &mock.invocation());
    assert!(fake.calls().is_empty());
}

#[test]
fn malformed_payload_is_ignored() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![]));
    let mut plugin = VimInput::with_helper(fake.clone());
    let bad = Event::Other { kind: "input-mode-changed".into(), data: "not-json".into() };
    plugin.handle_events(&[bad], &mock.invocation());
    assert!(fake.calls().is_empty());
}

// ---- 状态栏 ----

#[test]
fn status_bar_shows_english_after_switch() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    let item = &mock.status_items()["vim-input"];
    assert_eq!(item.text, "EN");
    // tooltip 含 remembered
    let tooltip = item.tooltip.clone().unwrap();
    assert!(tooltip.contains(WETYPE));
}

#[test]
fn status_bar_setting_off_skips_updates() {
    let mock = MockHost::install();
    mock.set_setting("statusBar", "false");
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert!(!mock.status_items().contains_key("vim-input"));
}

// ---- 命令 ----

#[test]
fn open_permissions_command_opens_permissions_page() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![]));
    let mut plugin = VimInput::with_helper(fake);
    // 命令成功返回 Ok(None)，且真的打开了权限设置页
    let result = plugin.run_command("open-permissions", &mock.invocation(), None).unwrap();
    assert_eq!(result, None);
    assert_eq!(mock.opened_permissions(), 1);
}

#[test]
fn unknown_command_is_not_found() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![]));
    let mut plugin = VimInput::with_helper(fake);
    // 未注册的命令仍按 NotFound 报错
    assert!(matches!(
        plugin.run_command("no-such-command", &mock.invocation(), None),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn switch_english_command_behaves_like_event() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.run_command("switch-english", &mock.invocation(), None).unwrap();
    assert_eq!(fake.calls(), vec![vec!["english".to_string()]]);
    assert_eq!(stored(&mock, "remembered").as_deref(), Some(WETYPE));
    assert_eq!(stored(&mock, "phase").as_deref(), Some("en"));
}

#[test]
fn restore_command_reads_and_selects() {
    let mock = MockHost::install();
    // 先切英记下 remembered，再 restore：read 到 ABC ≠ WETYPE → select 恢复
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.run_command("switch-english", &mock.invocation(), None).unwrap();
    plugin.run_command("restore", &mock.invocation(), None).unwrap();
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("zh"));
}

#[test]
fn toggle_overrides_enabled_setting() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![]));
    let mut plugin = VimInput::with_helper(fake);
    // 默认 enabled=true：第一次 toggle → 覆盖为 false，状态栏「关」
    plugin.run_command("toggle", &mock.invocation(), None).unwrap();
    assert_eq!(stored(&mock, "enabledOverride").as_deref(), Some("false"));
    assert_eq!(mock.status_items()["vim-input"].text, "关");
    // 第二次 toggle → 覆盖回 true
    plugin.run_command("toggle", &mock.invocation(), None).unwrap();
    assert_eq!(stored(&mock, "enabledOverride").as_deref(), Some("true"));
}

// ---- activate ----

#[test]
fn activate_subscribes_input_mode_changed() {
    let mock = MockHost::install();
    let mut plugin = VimInput::default();
    plugin.activate(&mock.context("viscum.vim-input")).unwrap();
    assert!(mock.subscriptions().contains(&EventKind::InputModeChanged));
}

// ---- HostHelperRunner：真实 run_command 包装 ----

#[test]
fn host_runner_sends_command_and_returns_stdout() {
    // install() 默认能力不含带值的 process:*，需显式授予 helper 程序名
    let mock = MockHost::install().with_capabilities(&["process:openidea-vim-input"]);
    mock.on_process("openidea-vim-input", |args, _stdin| {
        assert_eq!(args, &["english".to_string(), "--target".to_string(), ABC.to_string()]);
        Ok(ProcessOutput { status: Some(0), stdout: WETYPE.into(), stderr: String::new() })
    });
    let runner = HostHelperRunner;
    let out = runner.run(None, &["english", "--target", ABC]).unwrap();
    assert_eq!(out.stdout, WETYPE);
    // 确认程序名走的是授权的 helper
    assert_eq!(mock.process_runs()[0].program, "openidea-vim-input");
}

#[test]
fn host_runner_maps_denied_when_capability_missing() {
    // 只给 storage 能力：process:openidea-vim-input 未授权 → HelperError::Denied
    let _mock = MockHost::install().with_capabilities(&["storage"]);
    let runner = HostHelperRunner;
    assert!(matches!(runner.run(None, &["read"]), Err(HelperError::Denied(_))));
}

#[test]
fn host_runner_maps_nonzero_exit_to_failed() {
    // 同上：显式授予 process 能力，让调用走到 handler
    let mock = MockHost::install().with_capabilities(&["process:openidea-vim-input"]);
    mock.on_process("openidea-vim-input", |_args, _stdin| {
        Ok(ProcessOutput { status: Some(3), stdout: String::new(), stderr: "no such source".into() })
    });
    let runner = HostHelperRunner;
    match runner.run(None, &["english"]) {
        Err(HelperError::Failed { code, stderr }) => {
            assert_eq!(code, 3);
            assert_eq!(stderr, "no such source");
        }
        other => panic!("期望 Failed，实际 {other:?}"),
    }
}

// ---- 修正 1：授权成功后清掉 notified，将来再失败能再次通知 ----

#[test]
fn success_clears_notified_flag_allowing_second_notification() {
    let mock = MockHost::install();
    let err = || Err(HelperError::Failed { code: 3, stderr: "boom".into() });
    // 失败 → 成功 → 再失败：第二次失败必须再发一条通知
    let fake = Rc::new(FakeHelperRunner::new(vec![err(), ok(WETYPE), err()]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(mock.notifications_with_actions().len(), 1);
    // 成功路径清除 notified 标记
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(stored(&mock, "notified"), None);
    // 再次失败：第 2 条通知出现
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(mock.notifications_with_actions().len(), 2);
}

// ---- 修正 3：statusBar=false 时移除已有状态栏项 ----

#[test]
fn status_bar_setting_off_removes_existing_item() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // statusBar 默认 true：项已出现
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert!(mock.status_items().contains_key("vim-input"));
    // 关闭设置后：项被移除，而不是留着旧内容
    mock.set_setting("statusBar", "false");
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert!(!mock.status_items().contains_key("vim-input"));
}

#[test]
fn status_bar_setting_back_on_recreates_item() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(WETYPE), ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    mock.set_setting("statusBar", "false");
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert!(!mock.status_items().contains_key("vim-input"));
    // 设置切回 true：下一次 update_status_bar 重新设置
    mock.set_setting("statusBar", "true");
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert!(mock.status_items().contains_key("vim-input"));
}

// ---- englishSource 原样作为参数传递（含空格/中文）----

#[test]
fn english_source_with_spaces_and_chinese_passed_verbatim() {
    let mock = MockHost::install();
    // 源 ID 含空格与中文：必须作为单个 argv 元素原样传给 helper，不被拆分/改写
    let source = "com.test.Layout 空格版";
    mock.set_setting("englishSource", &format!("\"{source}\""));
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(fake.calls(), vec![vec![
        "english".to_string(),
        "--target".to_string(),
        source.to_string(),
    ]]);
}

// ---- 状态栏文本四态与 tooltip ----

#[test]
fn status_bar_shows_zh_after_restore() {
    let mock = MockHost::install();
    // insert 时 read 到 ABC ≠ remembered（微信输入法）→ select 恢复 → 状态栏「中」
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(mock.status_items()["vim-input"].text, "中");
}

#[test]
fn status_bar_shows_not_enabled_when_helper_off() {
    let mock = MockHost::install();
    // read 失败 → phase=off → 状态栏「未启用」
    let err = Err(HelperError::Failed { code: 4, stderr: "read failed".into() });
    let fake = Rc::new(FakeHelperRunner::new(vec![err]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(mock.status_items()["vim-input"].text, "未启用");
}

#[test]
fn status_bar_tooltip_contains_last_error() {
    let mock = MockHost::install();
    let err = Err(HelperError::Failed { code: 3, stderr: "boom".into() });
    let fake = Rc::new(FakeHelperRunner::new(vec![err]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    let tooltip = mock.status_items()["vim-input"].tooltip.clone().unwrap();
    assert!(tooltip.contains("boom"), "tooltip 应含 lastError，实际 {tooltip:?}");
}

// ---- context-aware 接线（编辑器驱动，走 MockHost::open_editor）----

/// context-aware 测试公共前置：打开 `contextAware` 并预置 remembered = WETYPE
/// （先发一条 normal 事件完成切英）。
fn setup_context_aware(mock: &MockHost, fake: &FakeHelperRunner, plugin: &mut VimInput) {
    mock.set_setting("contextAware", "true");
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(fake.calls().len(), 1, "预置切英应恰好调用一次 helper");
}

#[test]
fn context_aware_ascii_before_caret_skips_select() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // "hello| world"：光标前是 'o'（ASCII）→ 用户在英文语境里，跳过 select
    mock.open_editor("/project/a.rs", "rust", "hello world", &[(0, 5, 0, 5)]);
    setup_context_aware(&mock, &fake, &mut plugin);
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    // 只有预置 english + read，没有 select；phase 按实际源（ABC）= EN
    assert_eq!(fake.calls(), vec![
        vec!["english".to_string()],
        vec!["read".to_string()],
    ]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("en"));
    assert_eq!(mock.status_items()["vim-input"].text, "EN");
}

#[test]
fn context_aware_cjk_before_caret_restores() {
    let mock = MockHost::install();
    // "你好| world"：光标在 UTF-16 col 2，前一个字符是 '好'（非 ASCII）→ 恢复
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    mock.open_editor("/project/a.rs", "rust", "你好 world", &[(0, 2, 0, 2)]);
    setup_context_aware(&mock, &fake, &mut plugin);
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
}

#[test]
fn context_aware_line_start_restores() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // 行首取不到前一个字符：保守恢复
    mock.open_editor("/project/a.rs", "rust", "hello world", &[(0, 0, 0, 0)]);
    setup_context_aware(&mock, &fake, &mut plugin);
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
}

#[test]
fn context_aware_empty_document_restores() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // 空文档取不到前一个字符：保守恢复
    mock.open_editor("/project/a.rs", "rust", "", &[(0, 0, 0, 0)]);
    setup_context_aware(&mock, &fake, &mut plugin);
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
}

#[test]
fn context_aware_emoji_before_caret_restores() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // "😀|b"：😀 占 2 个 UTF-16 码元，光标在 col 3；前一字符是 emoji（非 ASCII）→ 恢复
    mock.open_editor("/project/a.rs", "rust", "a😀b", &[(0, 3, 0, 3)]);
    setup_context_aware(&mock, &fake, &mut plugin);
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
}

#[test]
fn context_aware_no_editor_restores() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // 无聚焦编辑器（没 open_editor）：取不到上下文，保守恢复
    setup_context_aware(&mock, &fake, &mut plugin);
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
}

#[test]
fn context_aware_disabled_setting_restores_even_ascii() {
    let mock = MockHost::install();
    // contextAware=false：设置优先，ASCII 前缀也照常恢复
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    mock.open_editor("/project/a.rs", "rust", "hello world", &[(0, 5, 0, 5)]);
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
}

#[test]
fn context_aware_newline_at_line_start_does_not_restore() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // 多行文档第 2 行行首：前一个字符是 '\n'（ASCII）→ 按现行规则不恢复。
    // 这是规则边界而非疏漏：ideavim_extension 同样把换行当 ASCII 处理。
    mock.open_editor("/project/a.rs", "rust", "foo\nbar", &[(1, 0, 1, 0)]);
    setup_context_aware(&mock, &fake, &mut plugin);
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    // 只有预置 english + read，没有 select
    assert_eq!(fake.calls().len(), 2);
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
}

#[test]
fn context_aware_without_editor_read_permission_restores() {
    // 只授予 storage：editor.read 未授权 → document/selections 读取失败 →
    // 取不到光标前字符，保守恢复（不能因为没授权就不恢复输入源）
    let mock = MockHost::install().with_capabilities(&["storage"]);
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    mock.set_setting("contextAware", "true");
    mock.open_editor("/project/a.rs", "rust", "hello world", &[(0, 5, 0, 5)]);
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
}

// ---- 修正 2：helper 调用传项目（进程在受信任项目根目录运行）----

#[test]
fn host_runner_passes_project_cwd_to_run_command() {
    let mock = MockHost::install().with_capabilities(&["process:openidea-vim-input"]);
    mock.on_process("openidea-vim-input", |_args, _stdin| {
        Ok(ProcessOutput { status: Some(0), stdout: String::new(), stderr: String::new() })
    });
    let runner = HostHelperRunner;
    // 调用上下文的项目根是 mock 默认的 /project
    let ctx = mock.invocation();
    runner.run(ctx.project().as_ref(), &["read"]).unwrap();
    assert_eq!(mock.process_runs()[0].cwd.as_deref(), Some("/project"));
}

#[test]
fn host_runner_without_project_runs_in_data_directory() {
    let mock = MockHost::install().with_capabilities(&["process:openidea-vim-input"]);
    mock.on_process("openidea-vim-input", |_args, _stdin| {
        Ok(ProcessOutput { status: Some(0), stdout: String::new(), stderr: String::new() })
    });
    let runner = HostHelperRunner;
    // project = None：进程落在插件数据目录（mock 记 cwd = None）
    runner.run(None, &["read"]).unwrap();
    assert_eq!(mock.process_runs()[0].cwd, None);
}

// ---- 修正 B：HelperError 分变体的指引文案 ----

#[test]
fn guidance_covers_all_error_variants() {
    // 未授权：指引到 Settings › Plugins 与授权名
    let denied = HelperError::Denied("process:openidea-vim-input".into()).guidance();
    assert!(denied.contains("Settings › Plugins"));
    assert!(denied.contains("process:openidea-vim-input"));
    // 退出码 3：目标输入源未启用，指引 englishSource 与系统设置
    let not_found = HelperError::Failed { code: 3, stderr: String::new() }.guidance();
    assert!(not_found.contains("englishSource"));
    // 退出码 4：TIS 不可用
    let tis = HelperError::Failed { code: 4, stderr: String::new() }.guidance();
    assert!(tis.contains("TIS 不可用"));
    // 退出码 -1：进程被终止
    let killed = HelperError::Failed { code: -1, stderr: String::new() }.guidance();
    assert!(killed.contains("进程被终止"));
    // 其它：找不到或无法运行，指引构建脚本
    let other = HelperError::Other("boom".into()).guidance();
    assert!(other.contains("build-helper.sh"));
}

#[test]
fn failure_notification_body_contains_variant_guidance() {
    // 五种错误逐个触发失败路径，断言通知正文带 summary 与对应指引关键词
    let cases: Vec<(Result<HelperOutput, HelperError>, &str)> = vec![
        (Err(HelperError::Denied("process:openidea-vim-input".into())), "Settings › Plugins"),
        (Err(HelperError::Failed { code: 3, stderr: "not found".into() }), "englishSource"),
        (Err(HelperError::Failed { code: 4, stderr: "tis".into() }), "TIS 不可用"),
        (Err(HelperError::Failed { code: -1, stderr: String::new() }), "进程被终止"),
        (Err(HelperError::Other("no such file".into())), "build-helper.sh"),
    ];
    for (answer, keyword) in cases {
        let mock = MockHost::install();
        let fake = Rc::new(FakeHelperRunner::new(vec![answer]));
        let mut plugin = VimInput::with_helper(fake);
        plugin.handle_events(&[mode_event("normal")], &mock.invocation());
        let notes = mock.notifications_with_actions();
        assert_eq!(notes.len(), 1, "错误 {keyword} 应触发恰好一条通知");
        let body = &notes[0].notification.body;
        assert!(body.contains('\n'), "正文应为 summary 与指引两行，实际 {body:?}");
        assert!(body.contains(keyword), "正文应含指引关键词 {keyword}，实际 {body:?}");
    }
}

// ---- 修正 C：成功路径的 helper stderr 写入 IDE 日志 ----

#[test]
fn successful_english_with_stderr_logs_info() {
    let mock = MockHost::install();
    // 切英成功但 helper 报了复核提示：应记一条 Info 日志
    let fake = Rc::new(FakeHelperRunner::new(vec![ok_with_stderr(WETYPE, "复核提示: 已是 ABC")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    let logs = mock.logs();
    assert_eq!(logs.len(), 1, "有 stderr 时应恰好记一条日志");
    assert_eq!(logs[0].0, LogLevel::Info);
    assert!(logs[0].1.contains("复核提示"), "日志应含 stderr 内容，实际 {:?}", logs[0].1);
}

#[test]
fn successful_select_with_stderr_logs_info() {
    let mock = MockHost::install();
    // 恢复路径：read 静默，select 成功但带 stderr → 记一条 Info
    let fake = Rc::new(FakeHelperRunner::new(vec![
        ok(WETYPE),
        ok(ABC),
        ok_with_stderr("", "复核提示: 延迟生效"),
    ]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    let logs = mock.logs();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].0, LogLevel::Info);
    assert!(logs[0].1.contains("延迟生效"));
}

#[test]
fn success_without_stderr_does_not_log() {
    let mock = MockHost::install();
    // stderr 为空的成功路径不产生日志
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert!(mock.logs().is_empty());
}

// ---- 补分支：replace 事件走恢复路径 ----

#[test]
fn replace_event_restores_remembered_source() {
    let mock = MockHost::install();
    // replace 与 insert 同语义：read 到 ABC ≠ remembered → select 恢复
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("replace")], &mock.invocation());
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("zh"));
}

// ---- 补分支：恢复路径 select 失败 → off + 恰一条通知 ----

#[test]
fn select_failure_reports_off_and_notifies_once() {
    let mock = MockHost::install();
    // read 成功但 select 失败：phase=off、通知恰好一条、lastError 带 stderr
    let fake = Rc::new(FakeHelperRunner::new(vec![
        ok(WETYPE),
        ok(ABC),
        Err(HelperError::Failed { code: 3, stderr: "select not found".into() }),
    ]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(stored(&mock, "phase").as_deref(), Some("off"));
    assert_eq!(mock.notifications_with_actions().len(), 1);
    assert!(stored(&mock, "lastError").unwrap().contains("select not found"));
}

// ---- 补分支：english 成功但 stdout 空 → 旧 remembered 保留 ----

#[test]
fn english_success_with_empty_stdout_keeps_old_remembered() {
    let mock = MockHost::install();
    // 第一轮记下微信输入法；第二轮 helper 没报上切换前源（stdout 空）→ 不覆盖旧值
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok("")]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(stored(&mock, "remembered").as_deref(), Some(WETYPE));
    assert_eq!(stored(&mock, "phase").as_deref(), Some("en"));
}

// ---- 补分支：无关事件批次与空批次 ----

#[test]
fn other_events_and_empty_batch_are_ignored() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // 只含其它 kind 的事件批次不触发 helper
    plugin.handle_events(&[Event::FileOpened("/project/a.rs".into())], &mock.invocation());
    // 空批次同样
    plugin.handle_events(&[], &mock.invocation());
    assert!(fake.calls().is_empty());
}

// ---- 补分支：实例重建后状态经 storage 存活 ----

#[test]
fn remembered_survives_instance_rebuild() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC), ok("")]));
    // 实例 A 处理 normal 后被回收（drop）
    let mut instance_a = VimInput::with_helper(fake.clone());
    instance_a.handle_events(&[mode_event("normal")], &mock.invocation());
    drop(instance_a);
    // 实例 B 处理 insert：仍能 select 到 A 记住的输入源
    let mut instance_b = VimInput::with_helper(fake.clone());
    instance_b.handle_events(&[mode_event("insert")], &mock.invocation());
    assert_eq!(fake.calls()[2], vec!["select".to_string(), WETYPE.to_string()]);
    assert_eq!(stored(&mock, "phase").as_deref(), Some("zh"));
}

#[test]
fn notified_and_override_survive_instance_rebuild() {
    let mock = MockHost::install();
    let err = || Err(HelperError::Failed { code: 3, stderr: "boom".into() });
    let fake = Rc::new(FakeHelperRunner::new(vec![err(), err()]));
    // 实例 A：toggle 关闭（写 enabledOverride=false）后被回收
    let mut instance_a = VimInput::with_helper(fake.clone());
    instance_a.run_command("toggle", &mock.invocation(), None).unwrap();
    drop(instance_a);
    // 实例 B：覆盖值仍生效，事件不调 helper
    let mut instance_b = VimInput::with_helper(fake.clone());
    instance_b.handle_events(&[mode_event("normal")], &mock.invocation());
    assert!(fake.calls().is_empty(), "enabledOverride 跨实例应仍关闭");
    // 实例 B 再 toggle 打开：事件调 helper 且失败，发第一条通知
    instance_b.run_command("toggle", &mock.invocation(), None).unwrap();
    instance_b.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(fake.calls().len(), 1);
    assert_eq!(mock.notifications_with_actions().len(), 1);
    drop(instance_b);
    // 实例 C：再次失败不重复通知（notified 跨实例生效）
    let mut instance_c = VimInput::with_helper(fake);
    instance_c.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(mock.notifications_with_actions().len(), 1);
}

// ---- 补分支：toggle 双向覆盖设置 ----

#[test]
fn toggle_overrides_disabled_setting_both_ways() {
    let mock = MockHost::install();
    // 设置 enabled=false：toggle 后事件真的调用 helper
    mock.set_setting("enabled", "false");
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    plugin.run_command("toggle", &mock.invocation(), None).unwrap();
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(fake.calls().len(), 1);
    // 再 toggle 关闭：事件不调 helper
    plugin.run_command("toggle", &mock.invocation(), None).unwrap();
    plugin.handle_events(&[mode_event("normal")], &mock.invocation());
    assert_eq!(fake.calls().len(), 1);
}

// ---- 补分支：多选区取第一个（主选区）判定 ----

#[test]
fn context_aware_uses_first_selection() {
    let mock = MockHost::install();
    let fake = Rc::new(FakeHelperRunner::new(vec![ok(WETYPE), ok(ABC)]));
    let mut plugin = VimInput::with_helper(fake.clone());
    // 第一组选区 (0,5)（前一个字符 ASCII）生效；第二组 (1,0) 行首会被忽略
    mock.open_editor("/project/a.rs", "rust", "hello world\n中文测试", &[(0, 5, 0, 5), (1, 0, 1, 0)]);
    setup_context_aware(&mock, &fake, &mut plugin);
    plugin.handle_events(&[mode_event("insert")], &mock.invocation());
    // 只有预置 english + read：第一个选区判定为 ASCII，不 select
    assert_eq!(fake.calls().len(), 2);
    assert_eq!(fake.calls()[1], vec!["read".to_string()]);
}

// ---- 补分支：HostHelperRunner 的信号杀死与 handler 缺失 ----

#[test]
fn host_runner_maps_signal_kill_to_failed() {
    let mock = MockHost::install().with_capabilities(&["process:openidea-vim-input"]);
    // status = None：进程被信号杀死，按 code -1 归入 Failed
    mock.on_process("openidea-vim-input", |_args, _stdin| {
        Ok(ProcessOutput { status: None, stdout: String::new(), stderr: "killed".into() })
    });
    let runner = HostHelperRunner;
    match runner.run(None, &["read"]) {
        Err(HelperError::Failed { code, stderr }) => {
            assert_eq!(code, -1);
            assert_eq!(stderr, "killed");
        }
        other => panic!("期望 Failed(-1)，实际 {other:?}"),
    }
}

#[test]
fn host_runner_maps_missing_handler_to_other() {
    // 授权了 process 但测试没注册 on_process handler：NotFound 映射为 Other
    let _mock = MockHost::install().with_capabilities(&["process:openidea-vim-input"]);
    let runner = HostHelperRunner;
    assert!(matches!(runner.run(None, &["read"]), Err(HelperError::Other(_))));
}
