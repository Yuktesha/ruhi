// SPDX-License-Identifier: Apache-2.0
import AppKit
import Foundation

private func check(_ condition: @autoclosure () -> Bool, _ message: String) {
    if !condition() {
        fputs("[FAIL] \(message)\n", stderr)
        exit(1)
    }
}

private func runKeyMapperTests() {
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(isFlagsChanged: true, keyCode: 57, modifierFlags: [.capsLock]),
            hasBuffer: false
        ) == .toggleMode,
        "CapsLock should map to .toggleMode"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(isFlagsChanged: true, keyCode: 57, modifierFlags: [.control, .capsLock]),
            hasBuffer: false
        ) == .cycleMode(forward: true),
        "Ctrl+CapsLock should map to .cycleMode(forward: true)"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(isFlagsChanged: true, keyCode: 57, modifierFlags: [.shift, .capsLock]),
            hasBuffer: false
        ) == .cycleMode(forward: false),
        "Shift+CapsLock should map to .cycleMode(forward: false)"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(isFlagsChanged: true, keyCode: 56, modifierFlags: [.shift]),
            hasBuffer: true
        ) == .passThrough,
        "Plain Shift flagsChanged should passThrough"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(keyCode: 8, modifierFlags: [.command], characters: "c", charactersIgnoringModifiers: "c"),
            hasBuffer: true
        ) == .passThrough,
        "Cmd+C should passThrough even when buffer is active"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(keyCode: 51, modifierFlags: [], characters: "\u{7F}", charactersIgnoringModifiers: "\u{7F}"),
            hasBuffer: true
        ) == .key("BackSpace"),
        "BackSpace with buffer should map to BackSpace"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(keyCode: 51, modifierFlags: [], characters: "\u{7F}", charactersIgnoringModifiers: "\u{7F}"),
            hasBuffer: false
        ) == .passThrough,
        "BackSpace without buffer should passThrough"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(keyCode: 36, modifierFlags: [], characters: "\r", charactersIgnoringModifiers: "\r"),
            hasBuffer: true
        ) == .key("Return"),
        "Return with buffer should map to Return"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(keyCode: 36, modifierFlags: [], characters: "\r", charactersIgnoringModifiers: "\r"),
            hasBuffer: false
        ) == .passThrough,
        "Return without buffer should passThrough"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(keyCode: 36, modifierFlags: [.shift], characters: "\r", charactersIgnoringModifiers: "\r"),
            hasBuffer: true
        ) == .key("Shift+Return"),
        "Shift+Return with buffer should map to Shift+Return"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(keyCode: 49, modifierFlags: [.shift], characters: " ", charactersIgnoringModifiers: " "),
            hasBuffer: false
        ) == .toggleFullwidth,
        "Shift+Space should map to .toggleFullwidth"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(keyCode: 8, modifierFlags: [.capsLock], characters: "C", charactersIgnoringModifiers: "c"),
            hasBuffer: false,
            isEnglishMode: false
        ) == .key("c"),
        "CapsLock LED in non-English mode without Shift should lowercase ASCII"
    )
    check(
        RuhiKeyMapper.map(
            RuhiKeyInput(keyCode: 8, modifierFlags: [.capsLock], characters: "C", charactersIgnoringModifiers: "c"),
            hasBuffer: false,
            isEnglishMode: true
        ) == .key("C"),
        "CapsLock LED in English mode should preserve uppercase ASCII"
    )
    print("[PASS] RuhiKeyMapper unit checks")
}

private func runUtf16OffsetTests() {
    let zh = "輸入"
    check(zh.utf16Offset(forScalarIndex: 0) == 0, "zh scalar 0 -> utf16 0")
    check(zh.utf16Offset(forScalarIndex: 1) == 1, "zh scalar 1 -> utf16 1")
    check(zh.utf16Offset(forScalarIndex: 2) == 2, "zh scalar 2 -> utf16 2")
    check(zh.utf16Offset(forScalarIndex: 99) == 2, "zh scalar 99 -> clamped 2")

    let emoji = "😀測試"
    check(emoji.utf16Offset(forScalarIndex: 0) == 0, "emoji scalar 0 -> utf16 0")
    check(emoji.utf16Offset(forScalarIndex: 1) == 2, "emoji scalar 1 -> utf16 2")
    check(emoji.utf16Offset(forScalarIndex: 2) == 3, "emoji scalar 2 -> utf16 3")
    check(emoji.utf16Offset(forScalarIndex: 3) == 4, "emoji scalar 3 -> utf16 4")
    check(emoji.utf16Offset(forScalarIndex: 10) == 4, "emoji scalar 10 -> clamped 4")
    print("[PASS] String.utf16Offset(forScalarIndex:) checks")
}

private func resolveTestDataDir() -> String {
    let env = ProcessInfo.processInfo.environment
    if let explicit = env["RUHI_TEST_DATA_DIR"], !explicit.isEmpty {
        return explicit
    }
    if let dataDir = env["RUHI_DATA_DIR"], !dataDir.isEmpty {
        return dataDir
    }
    let cwd = FileManager.default.currentDirectoryPath
    let candidates = [
        "\(cwd)/ruhi_lexicon/data",
        "\(cwd)/data",
        "\(cwd)/../ruhi_lexicon/data",
        "\(cwd)/../data",
    ]
    for path in candidates {
        if FileManager.default.fileExists(atPath: "\(path)/lexicon_core.tsv") {
            return path
        }
    }
    return "\(cwd)/ruhi_lexicon/data"
}

private func typeKeys(_ bridge: RuhiSessionBridge, _ keys: String) -> RuhiSessionSnapshot? {
    var last: RuhiSessionSnapshot?
    for scalar in keys.unicodeScalars {
        last = bridge.processKey(String(scalar))
    }
    return last
}

private func runSessionBridgeEndToEndTests() {
    let dataDir = resolveTestDataDir()
    check(
        FileManager.default.fileExists(atPath: "\(dataDir)/lexicon_core.tsv"),
        "Test data dir missing lexicon_core.tsv: \(dataDir)"
    )

    let tempDir = FileManager.default.temporaryDirectory
        .appendingPathComponent("ruhi_macos_test_\(UUID().uuidString)", isDirectory: true)
    try? FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: tempDir) }

    var cfg = RuhiMacConfig()
    check(cfg.enable_recent_cache == true, "RuhiMacConfig.enable_recent_cache should default to true")
    cfg.user_data_dir = tempDir.path
    cfg.mount_extensions = true
    cfg.backtick_inline_mode = "aux_ime"
    cfg.enable_neural_reranker = false
    cfg.enable_recent_cache = false
    cfg.enabled_keyboard_modes = [
        "hsu", "standard", "et26", "pinyin", "longkan", "four_corner",
        "cangjie", "array30", "japanese", "korean", "english",
    ]

    guard let bridge = RuhiSessionBridge(
        dataDir: dataDir,
        configJson: cfg.toSessionConfigJson(dataDir: dataDir)
    ) else {
        check(false, "Failed to create RuhiSessionBridge with dataDir=\(dataDir)")
        return
    }
    defer { bridge.close() }

    // 1. Hsu cxrxj -> "輸入", Return -> committed "輸入"
    let hsuSnap = typeKeys(bridge, "cxrxj")
    check(hsuSnap?.composed == "輸入", "Hsu cxrxj expected '輸入', got '\(hsuSnap?.composed ?? "<nil>")'")
    let hsuCommit = bridge.processKey("Return")
    check(hsuCommit?.committed_chunk == "輸入", "Hsu Return expected '輸入', got '\(hsuCommit?.committed_chunk ?? "<nil>")'")

    // 2. Standard sc + Up -> "你好"
    let stdMode = bridge.setKeyboardMode("standard")
    check(stdMode?.keyboard_mode == "standard", "Expected keyboard_mode == standard")
    _ = typeKeys(bridge, "sc")
    let upSnap = bridge.processKey("Up")
    check(upSnap?.show_candidates == true, "Standard sc + Up should show candidates")
    check(upSnap?.candidates.contains("你好") == true, "Standard sc + Up candidates should include '你好'")
    _ = bridge.reset()

    // 3. cycleMode (hsu -> standard -> ... -> longkan / english)
    _ = bridge.setKeyboardMode("hsu")
    var visited: [String] = ["hsu"]
    for _ in 0..<12 {
        if let cycled = bridge.cycleMode(forward: true) {
            visited.append(cycled.keyboard_mode)
        }
    }
    check(visited.contains("hsu"), "cycleMode should visit hsu")
    check(visited.contains("standard"), "cycleMode should visit standard")
    check(visited.contains("longkan"), "cycleMode should visit longkan")
    check(visited.contains("english"), "cycleMode should visit english")

    // 4. vi-telex vieejt -> "việt"
    if FileManager.default.fileExists(atPath: "\(dataDir)/extensions/vi-telex/manifest.toml") {
        let viMode = bridge.setKeyboardMode("vi-telex")
        check(viMode?.keyboard_mode == "vi-telex", "Expected keyboard_mode == vi-telex")
        let viSnap = typeKeys(bridge, "vieejt")
        check(viSnap?.composed == "việt", "vi-telex vieejt expected 'việt', got '\(viSnap?.composed ?? "<nil>")'")
        _ = bridge.reset()
    }

    // 5. setSurroundingPrefix cross-sentence pronoun disambiguation (我的太太吳玟蓉， + ㄊㄚ -> 她)
    _ = bridge.setKeyboardMode("standard")
    _ = bridge.setSurroundingPrefix("我的太太吳玟蓉，")
    let sheSnap = typeKeys(bridge, "w8 ")
    check(sheSnap?.composed == "她", "setSurroundingPrefix expected '她', got '\(sheSnap?.composed ?? "<nil>")'")
    _ = bridge.setSurroundingPrefix("")
    _ = bridge.reset()

    print("[PASS] RuhiSessionBridge end-to-end checks")
}

@main
enum RuhiMacOSBridgeTestRunner {
    static func main() {
        runKeyMapperTests()
        runUtf16OffsetTests()
        runSessionBridgeEndToEndTests()
        print("ALL MACOS BRIDGE TESTS PASSED")
    }
}
