// openidea-vim-input 原生 helper
// 功能：通过 Carbon TIS API 读取/切换 macOS 输入源，供 OpenIDEA 插件的 Vim 模式调用。
// 说明：单文件命令行工具，只依赖系统框架 Carbon/Foundation，无第三方库、无网络、无文件写入。
// 退出码契约：0 成功 / 2 用法错误 / 3 找不到目标输入源 / 4 TIS 不可用（含切换后复核不一致）。

import Foundation
import Carbon

// 退出码集中定义成常量，避免魔法数字散落各处；数值与命令契约一一对应
private let exitOk = Int32(0)             // 成功
private let exitUsage = Int32(2)          // 用法错误（未知命令/参数）
private let exitNotFound = Int32(3)       // 找不到目标输入源
private let exitTISUnavailable = Int32(4) // TIS 不可用（读取/枚举/切换失败/复核不一致）

// english 未指定 --target 时的英文键盘布局白名单（按优先级排序）。
// Apple 键盘布局都是拉丁布局；都不在已启用列表里则报错退出（退 3）。
private let englishLayoutWhitelist = [
    "com.apple.keylayout.ABC",
    "com.apple.keylayout.US",
    "com.apple.keylayout.British",
    "com.apple.keylayout.Australian",
    "com.apple.keylayout.Canadian",
]

/// 向 stderr 写一行中文错误/提示信息；正常路径不产生任何输出（契约要求 stderr 静默）
/// - Parameter message: 错误或提示内容（不含换行符，函数内部补齐）
private func stderrLine(_ message: String) {
    FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
}

/// 读取 TISInputSource 的 InputSourceID。
/// 口径说明：Input Mode 得到形如 com.tencent.inputmethod.wetype.pinyin 的 ID，
/// 键盘布局得到形如 com.apple.keylayout.ABC 的 ID（与 macism / im-select 输出一致）。
/// - Parameter source: TIS 返回的输入源对象
/// - Returns: 输入源 ID；属性缺失或类型不符时返回 nil
private func inputSourceID(of source: TISInputSource) -> String? {
    // TISGetInputSourceProperty 返回的指针指向源对象内部持有的属性，
    // 生命周期随源对象，不拥有引用，所以用 takeUnretainedValue 而不是 takeRetainedValue
    guard let ptr = TISGetInputSourceProperty(source, kTISPropertyInputSourceID) else { return nil }
    return Unmanaged<CFString>.fromOpaque(ptr).takeUnretainedValue() as String
}

/// 获取当前键盘输入源。
/// - Returns: 当前输入源对象；TIS 调用失败时返回 nil（调用方按退出码 4 处理）
private func currentInputSource() -> TISInputSource? {
    // TISCopyCurrent* 系列返回 +1 引用，需要 takeRetainedValue 接管所有权
    return TISCopyCurrentKeyboardInputSource()?.takeRetainedValue()
}

/// 枚举系统当前已启用的输入源（含键盘布局与输入法的 Input Mode）。
/// - Returns: 已启用输入源数组；TIS 调用失败或桥接异常时返回 nil
private func enabledInputSources() -> [TISInputSource]? {
    // 只取已启用（IsEnabled == true）的源：保证 english/select 的目标都是系统当前可选的
    let filter = [kTISPropertyInputSourceIsEnabled as String: true] as CFDictionary
    // includeAllInstalled 传 false：只要已启用的，不要装了但没启用的
    guard let unmanaged = TISCreateInputSourceList(filter, false) else { return nil }
    // CFArray → [TISInputSource] 桥接；正常必成功，失败按 TIS 不可用处理
    guard let sources = unmanaged.takeRetainedValue() as NSArray as? [TISInputSource] else { return nil }
    return sources
}

/// 选中一个输入源并复核切换结果。
/// 为什么复核：TISSelectInputSource 返回成功后，TIS 视角的"当前源"应等于目标。
/// 不一致时先等 20ms（焦点窗口刷新有延迟）重读一次；仍不一致按切换失败处理
/// （stderr 说明实际源与目标，退出码 4），不再静默退 0——插件需要如实感知失败。
/// - Parameters:
///   - target: 要选中的输入源对象
///   - targetID: 目标输入源 ID，用于复核比对
/// - Returns: TISSelectInputSource 的 OSStatus；noErr 表示调用且复核通过
private func selectAndVerify(target: TISInputSource, targetID: String) -> OSStatus {
    let status = TISSelectInputSource(target)
    // 非 noErr 属于 TIS 层面的操作失败，归入"TIS 不可用"桶（退出码 4）
    guard status == noErr else { return status }
    // 复核：切换后重新读当前源，与目标 ID 比对
    if let after = currentInputSource(), let afterID = inputSourceID(of: after), afterID != targetID {
        // 等 20ms 让系统刷新焦点窗口的输入源状态，再读一次
        usleep(20_000)
        if let retry = currentInputSource(), let retryID = inputSourceID(of: retry), retryID != targetID {
            // 重读仍不一致：切换没有真正生效，按失败退出（不再写提示仍退 0）
            stderrLine("错误：切换后当前输入源为 \(retryID)，与目标 \(targetID) 不一致")
            exit(exitTISUnavailable)
        }
    }
    return noErr
}

/// 打印用法说明（--help 命令），内容与命令契约保持一致
private func printUsage() {
    let text = """
    openidea-vim-input — 读取/切换 macOS 输入源

    用法:
      openidea-vim-input read                     打印当前输入源 ID
      openidea-vim-input english [--target <id>]  切换到英文键盘并打印切换前的输入源 ID
                                                  （未指定 --target 时按 ABC → US → British → Australian → Canadian 的顺序取第一个已启用的）
      openidea-vim-input select <id>              切换到指定 ID 的输入源
      openidea-vim-input version                  打印版本号
      openidea-vim-input --help                   打印本帮助

    退出码: 0 成功 / 2 用法错误 / 3 找不到目标输入源 / 4 TIS 不可用（含切换后复核不一致）
    """
    print(text)
}

/// read 命令：打印当前输入源 ID（一行）
private func cmdRead() -> Never {
    guard let source = currentInputSource(), let id = inputSourceID(of: source) else {
        // 读不到当前源或 ID 属性缺失，视为 TIS 不可用
        stderrLine("错误：无法获取当前输入源（TIS 不可用）")
        exit(exitTISUnavailable)
    }
    print(id)
    exit(exitOk)
}

/// english 命令：切换到英文键盘，stdout 打印切换前的输入源 ID。
/// 即使当前已是英文布局，也照常执行一次 TISSelectInputSource（契约要求）。
/// - Parameter rest: english 之后的参数，允许为空或 ["--target", "<id>"]
private func cmdEnglish(_ rest: [String]) -> Never {
    // 参数解析：只允许空或 --target <id>，其余一律按用法错误处理
    var targetID: String?
    switch rest.count {
    case 0:
        break // 未指定 --target，走默认的 ABC 优先策略
    case 2 where rest[0] == "--target":
        targetID = rest[1]
    default:
        stderrLine("错误：english 仅支持可选参数 --target <id>")
        exit(exitUsage)
    }

    // 先记录切换前的输入源 ID：成功路径最后必须打印它
    guard let current = currentInputSource(), let previousID = inputSourceID(of: current) else {
        stderrLine("错误：无法获取当前输入源（TIS 不可用）")
        exit(exitTISUnavailable)
    }

    guard let sources = enabledInputSources() else {
        stderrLine("错误：无法枚举已启用输入源（TIS 不可用）")
        exit(exitTISUnavailable)
    }

    // 目标选择：显式 --target 用 ID 精确匹配；未指定时按白名单顺序取第一个已启用的
    let target: TISInputSource?
    if let targetID = targetID {
        target = sources.first { inputSourceID(of: $0) == targetID }
    } else {
        // 逐个白名单 ID 查已启用列表，命中即停（ABC 优先，最后兜底 Canadian）
        target = englishLayoutWhitelist.lazy.compactMap { id in
            sources.first { inputSourceID(of: $0) == id }
        }.first
    }

    guard let target = target, let resolvedID = inputSourceID(of: target) else {
        // 显式 --target 未启用，或白名单里没有任何已启用英文键盘布局 → 退出码 3
        if let targetID = targetID {
            stderrLine("错误：找不到已启用的输入源：\(targetID)")
        } else {
            stderrLine("错误：系统没有已启用的英文键盘布局（ABC/US/British/Australian/Canadian）")
        }
        exit(exitNotFound)
    }

    let status = selectAndVerify(target: target, targetID: resolvedID)
    guard status == noErr else {
        stderrLine("错误：切换输入源失败（OSStatus=\(status)）")
        exit(exitTISUnavailable)
    }

    // 契约：打印切换前的 ID（哪怕切换目标与当前相同）
    print(previousID)
    exit(exitOk)
}

/// select 命令：切换到指定 ID 的已启用输入源，stdout 保持为空
/// - Parameter rest: select 之后的参数，必须恰好是 ["<id>"]
private func cmdSelect(_ rest: [String]) -> Never {
    // select 必须恰好带一个参数，多参数或无参数都算用法错误
    guard rest.count == 1 else {
        stderrLine("错误：select 需要恰好一个参数 <id>")
        exit(exitUsage)
    }
    let targetID = rest[0]

    guard let sources = enabledInputSources() else {
        stderrLine("错误：无法枚举已启用输入源（TIS 不可用）")
        exit(exitTISUnavailable)
    }

    guard let target = sources.first(where: { inputSourceID(of: $0) == targetID }) else {
        // 目标 ID 未在已启用列表中 → 退出码 3
        stderrLine("错误：找不到已启用的输入源：\(targetID)")
        exit(exitNotFound)
    }

    let status = selectAndVerify(target: target, targetID: targetID)
    guard status == noErr else {
        stderrLine("错误：切换输入源失败（OSStatus=\(status)）")
        exit(exitTISUnavailable)
    }

    // 契约：select 成功时 stdout 为空
    exit(exitOk)
}

// ===== 入口：按命令契约分发 =====
// 去掉 argv[0]（程序名本身），只留子命令与参数
let args = Array(CommandLine.arguments.dropFirst())

switch args.first {
case "--help":
    // --help 忽略多余参数，直接打印用法并以成功退出
    printUsage()
    exit(exitOk)
case "version":
    // 版本号固定字符串，随发版手动更新
    print("openidea-vim-input 0.1.0")
    exit(exitOk)
case "read":
    cmdRead()
case "english":
    cmdEnglish(Array(args.dropFirst()))
case "select":
    cmdSelect(Array(args.dropFirst()))
default:
    // 未知命令 / 无参数：stdout 保持为空，stderr 一行中文错误，退出码 2
    stderrLine("错误：未知命令「\(args.first ?? "")」，使用 --help 查看用法")
    exit(exitUsage)
}
