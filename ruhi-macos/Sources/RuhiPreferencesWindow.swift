// SPDX-License-Identifier: Apache-2.0
import AppKit
import SwiftUI

private struct RuhiModeOption: Identifiable {
    let id: String
    let label: String
}

private struct RuhiWesternLangOption: Identifiable {
    let id: String
    let label: String
}

private let ruhiAllModeOptions: [RuhiModeOption] = [
    RuhiModeOption(id: "hsu", label: "許氏雙拼 (許)"),
    RuhiModeOption(id: "standard", label: "標準大千 (注)"),
    RuhiModeOption(id: "et26", label: "倚天26鍵 (倚)"),
    RuhiModeOption(id: "pinyin", label: "漢語／通用拼音 (拼)"),
    RuhiModeOption(id: "longkan", label: "龍龕形音 (龍)"),
    RuhiModeOption(id: "four_corner", label: "四角號碼 (四)"),
    RuhiModeOption(id: "cangjie", label: "倉頡拆碼 (倉)"),
    RuhiModeOption(id: "array30", label: "行列30 (行)"),
    RuhiModeOption(id: "japanese", label: "日文漢字 (日)"),
    RuhiModeOption(id: "korean", label: "韓文漢字 (韓)"),
    RuhiModeOption(id: "english", label: "歐文羅馬 (歐)"),
]

private let ruhiWesternLangOptions: [RuhiWesternLangOption] = [
    RuhiWesternLangOption(id: "en", label: "英語 (English)"),
    RuhiWesternLangOption(id: "sa_am", label: "梵語／阿南達瑪迦羅馬轉寫 (sa_am)"),
    RuhiWesternLangOption(id: "fr", label: "法語 (Français)"),
    RuhiWesternLangOption(id: "de", label: "德語 (Deutsch)"),
    RuhiWesternLangOption(id: "es", label: "西班牙語 (Español)"),
]

public struct RuhiPreferencesView: View {
    @State private var config: RuhiMacConfig
    @State private var statusMessage: String = ""
    @State private var modelPathDetected: String = RuhiMacPaths.resolveNeuralModelPath()
    @State private var rerankerExeDetected: String = RuhiMacPaths.resolveRerankerExecutablePath()
    @State private var manualURL: URL? = RuhiMacPaths.resolveManualURL()

    public init(config: RuhiMacConfig = RuhiMacConfigStore.load()) {
        _config = State(initialValue: config)
    }

    public var body: some View {
        VStack(spacing: 0) {
            Form {
                Section("鍵盤與操作") {
                    Picker("中文主注音配置", selection: $config.chinese_keyboard_mode) {
                        Text("許氏雙拼 (hsu)").tag("hsu")
                        Text("標準大千 (standard)").tag("standard")
                        Text("倚天26鍵 (et26)").tag("et26")
                        Text("漢語／通用拼音 (pinyin)").tag("pinyin")
                    }

                    Picker("預設起始模式", selection: $config.initial_keyboard_mode) {
                        ForEach(ruhiAllModeOptions) { mode in
                            Text(mode.label).tag(mode.id)
                        }
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        Text("啟用輸入模式（循環切換清單）")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), alignment: .leading)], spacing: 6) {
                            ForEach(ruhiAllModeOptions) { mode in
                                Toggle(mode.label, isOn: modeBinding(for: mode.id))
                                    .toggleStyle(.checkbox)
                            }
                        }
                    }
                    .padding(.vertical, 4)

                    Picker("標點上字策略", selection: $config.punctuation_commit_mode) {
                        Text("A：標點與前文保留於緩衝區").tag("A")
                        Text("B：僅於結尾標點自動上字").tag("B")
                        Text("C：遇到標點即連同前文上字（預設）").tag("C")
                    }

                    Picker("候選快選鍵", selection: $config.candidate_quick_key) {
                        Text("自動依輸入模式切換 (auto)").tag("auto")
                        Text("數字鍵 1–9 (1234)").tag("1234")
                        Text("許氏鍵盤 A–L (asdf)").tag("asdf")
                    }

                    Picker("Tab 鍵行為", selection: $config.tab_key_mode) {
                        Text("關聯詞組聯想 (associative)").tag("associative")
                        Text("字詞斷詞切分 (boundary_cut)").tag("boundary_cut")
                    }

                    Toggle("允許 Shift + Space 切換全形／半形", isOn: $config.shift_space_toggle_fullwidth)
                }

                Section("語意與多語系") {
                    Toggle("啟用異體字雙寫記憶", isOn: $config.variant_memory_enabled)
                    Toggle("啟用近期詞彙與改字快取記憶 (Cache LM)", isOn: $config.enable_recent_cache)

                    Picker("異體字偏好預設集", selection: $config.variant_preset) {
                        Text("通用均衡 (general)").tag("general")
                        Text("教育部標準 (official_tw)").tag("official_tw")
                        Text("個人自訂偏好 (custom)").tag("custom")
                    }

                    Picker("文言／白話語域模式", selection: $config.classical_mode) {
                        Text("自動偵測 (auto)").tag("auto")
                        Text("現代白話優先 (modern)").tag("modern")
                        Text("文言典籍優先 (classical)").tag("classical")
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        Text("歐文與羅馬轉寫語種")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 220), alignment: .leading)], spacing: 6) {
                            ForEach(ruhiWesternLangOptions) { lang in
                                Toggle(lang.label, isOn: westernLangBinding(for: lang.id))
                                    .toggleStyle(.checkbox)
                            }
                        }
                    }
                    .padding(.vertical, 4)

                    Toggle("掛載 P2-4 擴充輸入法套件（如越南語 Telex／法語 AZERTY）", isOn: $config.mount_extensions)
                }

                Section("雙向神經重排與資料維護") {
                    Toggle("啟用雙向輕量神經語意重排 (RLNM)", isOn: $config.enable_neural_reranker)

                    HStack(alignment: .firstTextBaseline) {
                        Text("模型偵測狀態")
                        Spacer(minLength: 12)
                        if modelPathDetected.isEmpty {
                            Text("未偵測到 rlnm_zh_tw.bin（將靜默回退至核心 Viterbi）")
                                .foregroundStyle(.secondary)
                        } else {
                            Text("已偵測模型：\(modelPathDetected)")
                                .foregroundStyle(.green)
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                    }

                    HStack(alignment: .firstTextBaseline) {
                        Text("重排服務程式")
                        Spacer(minLength: 12)
                        if rerankerExeDetected.isEmpty {
                            Text("未偵測到獨立 ruhi_reranker 執行檔")
                                .foregroundStyle(.secondary)
                        } else {
                            Text("已就緒：\(rerankerExeDetected)")
                                .foregroundStyle(.green)
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                    }

                    HStack(spacing: 12) {
                        Button("開啟使用者資料夾") {
                            openAppSupportFolder()
                        }
                        Button("開啟《完整使用者手冊》") {
                            openUserManual()
                        }
                        .disabled(manualURL == nil)
                    }
                }
            }
            .ruhiGroupedFormStyle()

            Divider()

            HStack {
                if !statusMessage.isEmpty {
                    Text(statusMessage)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("重設為預設值") {
                    config = RuhiMacConfig()
                    statusMessage = "已載入預設設定，請點選「儲存設定」套用。"
                }
                Button("儲存設定") {
                    saveConfig()
                }
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.borderedProminent)
            }
            .padding(14)
        }
        .frame(minWidth: 640, minHeight: 620)
        .onAppear {
            modelPathDetected = RuhiMacPaths.resolveNeuralModelPath()
            rerankerExeDetected = RuhiMacPaths.resolveRerankerExecutablePath()
            manualURL = RuhiMacPaths.resolveManualURL()
        }
    }

    private func modeBinding(for modeId: String) -> Binding<Bool> {
        Binding(
            get: { config.enabled_keyboard_modes.contains(modeId) },
            set: { enabled in
                if enabled {
                    if !config.enabled_keyboard_modes.contains(modeId) {
                        config.enabled_keyboard_modes.append(modeId)
                    }
                } else if config.enabled_keyboard_modes.count > 1 {
                    config.enabled_keyboard_modes.removeAll { $0 == modeId }
                }
            }
        )
    }

    private func westernLangBinding(for langId: String) -> Binding<Bool> {
        Binding(
            get: { config.western_languages.contains(langId) },
            set: { enabled in
                if enabled {
                    if !config.western_languages.contains(langId) {
                        config.western_languages.append(langId)
                    }
                } else if config.western_languages.count > 1 {
                    config.western_languages.removeAll { $0 == langId }
                }
            }
        )
    }

    private func openAppSupportFolder() {
        let dir = RuhiMacPaths.appSupportDir
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        NSWorkspace.shared.open(dir)
    }

    private func openUserManual() {
        if let url = RuhiMacPaths.resolveManualURL() {
            NSWorkspace.shared.open(url)
        }
    }

    private func saveConfig() {
        do {
            try RuhiMacConfigStore.save(config)
            statusMessage = "設定已儲存並即時套用。"
        } catch {
            statusMessage = "儲存失敗：\(error.localizedDescription)"
        }
    }
}

public final class RuhiPreferencesWindowController: NSObject, NSWindowDelegate {
    public static let shared = RuhiPreferencesWindowController()

    private var window: NSWindow?

    public func showWindow() {
        if let existing = window {
            existing.contentView = NSHostingView(rootView: RuhiPreferencesView(config: RuhiMacConfigStore.load()))
            NSApp.activate(ignoringOtherApps: true)
            existing.makeKeyAndOrderFront(nil)
            return
        }

        let hosting = NSHostingView(rootView: RuhiPreferencesView(config: RuhiMacConfigStore.load()))
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 680, height: 680),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        win.title = "如喜輸入法 RuhI 偏好設定"
        win.contentView = hosting
        win.isReleasedWhenClosed = false
        win.delegate = self
        win.center()
        self.window = win

        NSApp.activate(ignoringOtherApps: true)
        win.makeKeyAndOrderFront(nil)
    }
}

private extension View {
    @ViewBuilder
    func ruhiGroupedFormStyle() -> some View {
        if #available(macOS 13.0, *) {
            self.formStyle(.grouped)
        } else {
            self.padding(16)
        }
    }
}
