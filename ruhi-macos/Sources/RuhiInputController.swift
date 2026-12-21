// SPDX-License-Identifier: Apache-2.0
import AppKit
import Foundation
import InputMethodKit

@objc(RuhiInputController)
public final class RuhiInputController: IMKInputController {
    private static let modeMenuItems: [(id: String, title: String)] = [
        ("hsu", "許氏雙拼 (許)"),
        ("standard", "標準大千 (注)"),
        ("et26", "倚天26鍵 (倚)"),
        ("pinyin", "漢語／通用拼音 (拼)"),
        ("longkan", "龍龕形音 (龍)"),
        ("four_corner", "四角號碼 (四)"),
        ("cangjie", "倉頡拆碼 (倉)"),
        ("array30", "行列30 (行)"),
        ("japanese", "日文漢字 (日)"),
        ("korean", "韓文漢字 (韓)"),
        ("english", "歐文羅馬 (歐)"),
    ]

    private var session: RuhiSessionBridge?
    private var currentConfig: RuhiMacConfig = RuhiMacConfigStore.load()
    private var resolvedDataDir: String = RuhiMacPaths.resolveDataDir()
    private var lastSnapshot: RuhiSessionSnapshot?
    private var hadMarkedText: Bool = false
    private var lastCapsLockState: Bool?
    private var lastModifierCycleTime: TimeInterval = 0
    private var lastSyncedSurroundingPrefix: String = ""
    private var configObserver: NSObjectProtocol?
    private let appDisplayVersion: String = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.9.26.12.21"

    public override init!(server: IMKServer!, delegate: Any!, client inputClient: Any!) {
        super.init(server: server, delegate: delegate, client: inputClient)
        setupConfigObserver()
    }

    deinit {
        if let observer = configObserver {
            NotificationCenter.default.removeObserver(observer)
            configObserver = nil
        }
    }

    private func setupConfigObserver() {
        configObserver = NotificationCenter.default.addObserver(
            forName: RuhiMacConfigStore.configDidChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            self?.reloadConfigFromStore()
        }
    }

    private func reloadConfigFromStore() {
        let updated = RuhiMacConfigStore.load()
        currentConfig = updated
        guard let session else { return }
        let json = updated.toSessionConfigJson(dataDir: resolvedDataDir)
        if let snap = session.applyConfig(json) {
            lastSnapshot = snap
        }
    }

    @discardableResult
    private func ensureSession() -> RuhiSessionBridge? {
        if let existing = session {
            return existing
        }
        currentConfig = RuhiMacConfigStore.load()
        resolvedDataDir = RuhiMacPaths.resolveDataDir()
        let json = currentConfig.toSessionConfigJson(dataDir: resolvedDataDir)
        guard let created = RuhiSessionBridge(dataDir: resolvedDataDir, configJson: json) else {
            return nil
        }
        self.session = created
        self.lastSnapshot = created.getState()
        return created
    }

    public override func recognizedEvents(_ sender: Any!) -> Int {
        let mask = NSEvent.EventTypeMask.keyDown.union(.flagsChanged)
        return Int(mask.rawValue)
    }

    public override func activateServer(_ sender: Any!) {
        super.activateServer(sender)
        lastCapsLockState = NSEvent.modifierFlags.contains(.capsLock)
        RuhiCandidatePanel.shared.onSelectCandidate = { [weak self] index in
            self?.handleCandidateSelection(index: index)
        }
        _ = ensureSession()
        RuhiCandidatePanel.shared.hide()
    }

    public override func deactivateServer(_ sender: Any!) {
        if let session, lastSnapshot?.has_buffer == true {
            if let snap = session.commitAll() {
                applySnapshot(snap, client: resolveClient(sender))
            }
        }
        RuhiCandidatePanel.shared.hide()
        lastSyncedSurroundingPrefix = ""
        super.deactivateServer(sender)
    }

    public override func commitComposition(_ sender: Any!) {
        guard let session, lastSnapshot?.has_buffer == true else {
            RuhiCandidatePanel.shared.hide()
            return
        }
        if let snap = session.commitAll() {
            applySnapshot(snap, client: resolveClient(sender))
        }
    }

    public override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let event else { return false }
        guard event.type == .keyDown || event.type == .flagsChanged else {
            return false
        }

        let input = RuhiKeyInput(event: event)

        if input.isFlagsChanged {
            guard input.keyCode == 57 else { return false }
            let currentCaps = input.modifierFlags.contains(.capsLock)
            let hasMod = input.modifierFlags.contains(.control) || input.modifierFlags.contains(.shift)
            if !hasMod {
                if let prev = lastCapsLockState, prev == currentCaps {
                    return false
                }
                lastCapsLockState = currentCaps
            } else {
                let now = ProcessInfo.processInfo.systemUptime
                if let prev = lastCapsLockState, prev != currentCaps {
                    lastCapsLockState = currentCaps
                    lastModifierCycleTime = now
                } else if now - lastModifierCycleTime > 0.25 {
                    lastModifierCycleTime = now
                } else {
                    return false
                }
            }
        }

        guard let session = ensureSession() else {
            return false
        }

        let hasBuffer = lastSnapshot?.has_buffer ?? false
        let fullwidth = lastSnapshot?.fullwidth_mode ?? false
        let isEnglish = (lastSnapshot?.keyboard_mode == "english")
        let mapped = RuhiKeyMapper.map(
            input,
            hasBuffer: hasBuffer,
            fullwidthMode: fullwidth,
            isEnglishMode: isEnglish
        )

        let textClient = resolveClient(sender)

        switch mapped {
        case .passThrough:
            return false

        case .toggleMode:
            guard let snap = session.toggleMode() else { return false }
            applySnapshot(snap, client: textClient)
            return true

        case .cycleMode(let forward):
            guard let snap = session.cycleMode(forward: forward) else { return false }
            applySnapshot(snap, client: textClient)
            return true

        case .toggleFullwidth:
            if currentConfig.shift_space_toggle_fullwidth {
                guard let snap = session.toggleFullwidth() else { return false }
                applySnapshot(snap, client: textClient)
                return true
            }
            if !hasBuffer && !fullwidth {
                return false
            }
            guard let snap = session.processKey("Space") else { return false }
            applySnapshot(snap, client: textClient)
            return true

        case .key(let keyStr):
            if !hasBuffer, let textClient {
                syncSurroundingPrefix(from: textClient, into: session)
            }
            guard let snap = session.processKey(keyStr) else { return false }
            if snap.action == "none" && !snap.has_buffer && snap.committed_chunk.isEmpty {
                return false
            }
            applySnapshot(snap, client: textClient)
            return true
        }
    }

    public override func menu() -> NSMenu! {
        let menu = NSMenu(title: "如喜輸入法 RuhI")
        let currentMode = lastSnapshot?.keyboard_mode ?? currentConfig.initial_keyboard_mode
        let isFullwidth = lastSnapshot?.fullwidth_mode ?? false

        for itemInfo in Self.modeMenuItems {
            let item = NSMenuItem(
                title: itemInfo.title,
                action: #selector(selectKeyboardModeFromMenu(_:)),
                keyEquivalent: ""
            )
            item.representedObject = itemInfo.id
            item.state = (currentMode == itemInfo.id) ? .on : .off
            menu.addItem(item)
        }

        menu.addItem(.separator())

        let fullwidthItem = NSMenuItem(
            title: "全形／半形切換 (Shift+Space)",
            action: #selector(toggleFullwidthFromMenu(_:)),
            keyEquivalent: ""
        )
        fullwidthItem.state = isFullwidth ? .on : .off
        menu.addItem(fullwidthItem)

        menu.addItem(.separator())

        menu.addItem(NSMenuItem(
            title: "偏好設定⋯",
            action: #selector(openPreferences(_:)),
            keyEquivalent: ","
        ))
        menu.addItem(NSMenuItem(
            title: "完整使用者手冊",
            action: #selector(openUserManual(_:)),
            keyEquivalent: ""
        ))
        menu.addItem(NSMenuItem(
            title: "關於 如喜輸入法 RuhI v\(appDisplayVersion)",
            action: #selector(showAbout(_:)),
            keyEquivalent: ""
        ))

        return menu
    }

    @objc private func selectKeyboardModeFromMenu(_ sender: NSMenuItem) {
        guard let modeId = sender.representedObject as? String,
              let session = ensureSession(),
              let snap = session.setKeyboardMode(modeId)
        else {
            return
        }
        applySnapshot(snap, client: resolveClient(nil))
    }

    @objc private func toggleFullwidthFromMenu(_ sender: Any?) {
        guard let session = ensureSession(),
              let snap = session.toggleFullwidth()
        else {
            return
        }
        applySnapshot(snap, client: resolveClient(nil))
    }

    @objc private func openPreferences(_ sender: Any?) {
        RuhiPreferencesWindowController.shared.showWindow()
    }

    @objc private func openUserManual(_ sender: Any?) {
        if let url = RuhiMacPaths.resolveManualURL() {
            NSWorkspace.shared.open(url)
        } else {
            let alert = NSAlert()
            alert.messageText = "找不到使用者手冊"
            alert.informativeText = "請確認應用程式套件內是否包含 USER_MANUAL.md。"
            NSApp.activate(ignoringOtherApps: true)
            alert.runModal()
        }
    }

    @objc private func showAbout(_ sender: Any?) {
        NSApp.activate(ignoringOtherApps: true)
        NSApp.orderFrontStandardAboutPanel(options: [
            .applicationName: "如喜輸入法 RuhI",
            .applicationVersion: appDisplayVersion,
            .version: "10",
        ])
    }

    private func handleCandidateSelection(index: Int32) {
        guard let session = ensureSession(),
              let snap = session.selectCandidate(index: index)
        else {
            return
        }
        applySnapshot(snap, client: resolveClient(nil))
    }

    private func resolveClient(_ sender: Any?) -> (any IMKTextInput)? {
        if let typed = sender as? (any IMKTextInput) {
            return typed
        }
        return self.client()
    }

    private func applySnapshot(_ snapshot: RuhiSessionSnapshot, client: (any IMKTextInput)?) {
        lastSnapshot = snapshot

        if let client {
            if !snapshot.committed_chunk.isEmpty {
                client.insertText(
                    snapshot.committed_chunk,
                    replacementRange: NSRange(location: NSNotFound, length: 0)
                )
            }

            let displayText = !snapshot.composed.isEmpty ? snapshot.composed : snapshot.preedit
            if snapshot.has_buffer && !displayText.isEmpty {
                let utf16Cursor = displayText.utf16Offset(forScalarIndex: snapshot.cursor_pos)
                let attr = NSMutableAttributedString(
                    string: displayText,
                    attributes: [.underlineStyle: NSUnderlineStyle.single.rawValue]
                )
                if !snapshot.composed.isEmpty,
                   snapshot.selection_start >= 0,
                   snapshot.selection_end > snapshot.selection_start
                {
                    let sUtf16 = displayText.utf16Offset(forScalarIndex: Int(snapshot.selection_start))
                    let eUtf16 = displayText.utf16Offset(forScalarIndex: Int(snapshot.selection_end))
                    if eUtf16 > sUtf16 && eUtf16 <= attr.length {
                        attr.addAttributes(
                            [
                                .underlineStyle: NSUnderlineStyle.thick.rawValue,
                                .backgroundColor: NSColor.selectedTextBackgroundColor.withAlphaComponent(0.35),
                            ],
                            range: NSRange(location: sUtf16, length: eUtf16 - sUtf16)
                        )
                    }
                }
                client.setMarkedText(
                    attr,
                    selectionRange: NSRange(location: utf16Cursor, length: 0),
                    replacementRange: NSRange(location: NSNotFound, length: 0)
                )
                hadMarkedText = true
            } else if hadMarkedText {
                client.setMarkedText(
                    "",
                    selectionRange: NSRange(location: 0, length: 0),
                    replacementRange: NSRange(location: NSNotFound, length: 0)
                )
                hadMarkedText = false
            }
        }

        if snapshot.show_candidates && !snapshot.candidates.isEmpty {
            let caret = resolveCaretRect(client: client, fallbackCursor: snapshot.cursor_pos)
            RuhiCandidatePanel.shared.update(snapshot: snapshot, caretRect: caret)
        } else {
            RuhiCandidatePanel.shared.hide()
        }
    }

    private func resolveCaretRect(client: (any IMKTextInput)?, fallbackCursor: Int) -> NSRect {
        var lineRect = NSRect.zero
        if let client {
            let charIndex = max(0, fallbackCursor)
            _ = client.attributes(forCharacterIndex: charIndex, lineHeightRectangle: &lineRect)
        }
        if lineRect == .zero {
            let mouse = NSEvent.mouseLocation
            lineRect = NSRect(x: mouse.x, y: mouse.y, width: 2, height: 18)
        }
        return lineRect
    }

    private func syncSurroundingPrefix(from client: any IMKTextInput, into session: RuhiSessionBridge) {
        let sel = client.selectedRange()
        guard sel.location != NSNotFound else {
            return
        }
        if sel.location == 0 {
            if !lastSyncedSurroundingPrefix.isEmpty {
                lastSyncedSurroundingPrefix = ""
                _ = session.setSurroundingPrefix("")
            }
            return
        }
        let fetchLen = min(sel.location, 64)
        let range = NSRange(location: sel.location - fetchLen, length: fetchLen)
        guard let raw = client.attributedSubstring(from: range)?.string else {
            return
        }
        let normalized: String
        if let paraBreak = raw.range(of: "\n\n", options: .backwards) {
            normalized = String(raw[paraBreak.upperBound...])
        } else if let crlfBreak = raw.range(of: "\r\n\r\n", options: .backwards) {
            normalized = String(raw[crlfBreak.upperBound...])
        } else {
            normalized = raw
        }
        guard normalized != lastSyncedSurroundingPrefix else {
            return
        }
        lastSyncedSurroundingPrefix = normalized
        _ = session.setSurroundingPrefix(normalized)
    }
}
