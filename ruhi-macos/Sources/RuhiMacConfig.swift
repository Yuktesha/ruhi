// SPDX-License-Identifier: Apache-2.0
import Foundation

/// Standard macOS paths for RuhI data, configuration, user caches, and optional neural reranker assets.
public enum RuhiMacPaths {
    public static var appSupportDir: URL {
        let fm = FileManager.default
        let base = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? fm.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support", isDirectory: true)
        return base.appendingPathComponent("RuhI", isDirectory: true)
    }

    public static var configFileURL: URL {
        appSupportDir.appendingPathComponent("config.json", isDirectory: false)
    }

    public static var userDataDirURL: URL {
        appSupportDir
    }

    private static func hasCoreLexicon(in dir: URL) -> Bool {
        FileManager.default.fileExists(atPath: dir.appendingPathComponent("lexicon_core.tsv").path)
    }

    private static func isDirectory(_ url: URL) -> Bool {
        var isDir: ObjCBool = false
        return FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir) && isDir.boolValue
    }

    public static func resolveDataDir() -> String {
        if let envRaw = ProcessInfo.processInfo.environment["RUHI_DATA_DIR"]?.trimmingCharacters(in: .whitespacesAndNewlines),
           !envRaw.isEmpty
        {
            let envURL = URL(fileURLWithPath: envRaw, isDirectory: true)
            if hasCoreLexicon(in: envURL) || isDirectory(envURL) {
                return envURL.path
            }
        }

        let userDataSubdir = appSupportDir.appendingPathComponent("data", isDirectory: true)
        if hasCoreLexicon(in: userDataSubdir) {
            return userDataSubdir.path
        }

        if let bundleData = Bundle.main.resourceURL?.appendingPathComponent("data", isDirectory: true),
           hasCoreLexicon(in: bundleData) || isDirectory(bundleData)
        {
            return bundleData.path
        }

        if let bundleResource = Bundle.main.resourceURL {
            return bundleResource.appendingPathComponent("data", isDirectory: true).path
        }
        return userDataSubdir.path
    }

    public static func resolveRerankerExecutablePath() -> String {
        let exeURL = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/ruhi_reranker", isDirectory: false)
        if FileManager.default.isExecutableFile(atPath: exeURL.path) {
            return exeURL.path
        }
        return ""
    }

    public static func resolveNeuralModelPath() -> String {
        let fm = FileManager.default
        let userModel = appSupportDir
            .appendingPathComponent("data", isDirectory: true)
            .appendingPathComponent("rlnm_zh_tw.bin", isDirectory: false)
        if fm.fileExists(atPath: userModel.path) {
            return userModel.path
        }

        let dataModel = URL(fileURLWithPath: resolveDataDir(), isDirectory: true)
            .appendingPathComponent("rlnm_zh_tw.bin", isDirectory: false)
        if fm.fileExists(atPath: dataModel.path) {
            return dataModel.path
        }
        return ""
    }

    public static func resolveManualURL() -> URL? {
        let fm = FileManager.default
        if let bundleManual = Bundle.main.resourceURL?.appendingPathComponent("USER_MANUAL.md", isDirectory: false),
           fm.fileExists(atPath: bundleManual.path)
        {
            return bundleManual
        }
        let userManual = appSupportDir.appendingPathComponent("USER_MANUAL.md", isDirectory: false)
        if fm.fileExists(atPath: userManual.path) {
            return userManual
        }
        return nil
    }
}

/// Complete macOS configuration matching `RuhiSessionConfig` fields verbatim.
public struct RuhiMacConfig: Codable, Equatable, Sendable {
    public static let desktopDefaultModes: [String] = [
        "hsu",
        "standard",
        "et26",
        "pinyin",
        "longkan",
        "four_corner",
        "cangjie",
        "array30",
        "japanese",
        "korean",
        "english",
    ]

    public var western_languages: [String]
    public var halfwidth_punct_mode: String
    public var candidate_quick_key: String
    public var tab_key_mode: String
    public var tilde_toggle_mode: String
    public var shift_space_toggle_fullwidth: Bool
    public var enable_mixed_english: Bool
    public var initial_keyboard_mode: String
    public var chinese_keyboard_mode: String
    public var variant_memory_enabled: Bool
    public var enable_recent_cache: Bool
    public var variant_preset: String
    public var classical_mode: String
    public var punctuation_commit_mode: String
    public var user_data_dir: String
    public var enabled_keyboard_modes: [String]
    public var backtick_inline_mode: String
    public var mount_extensions: Bool
    public var enable_neural_reranker: Bool
    public var neural_reranker_lambda: Double
    public var neural_reranker_timeout_ms: Int
    public var neural_reranker_exe_path: String
    public var neural_reranker_model_path: String

    public init(
        western_languages: [String] = ["en", "sa_am"],
        halfwidth_punct_mode: String = "fullwidth",
        candidate_quick_key: String = "auto",
        tab_key_mode: String = "associative",
        tilde_toggle_mode: String = "punct",
        shift_space_toggle_fullwidth: Bool = true,
        enable_mixed_english: Bool = false,
        initial_keyboard_mode: String = "hsu",
        chinese_keyboard_mode: String = "hsu",
        variant_memory_enabled: Bool = true,
        enable_recent_cache: Bool = true,
        variant_preset: String = "general",
        classical_mode: String = "auto",
        punctuation_commit_mode: String = "C",
        user_data_dir: String = RuhiMacPaths.userDataDirURL.path,
        enabled_keyboard_modes: [String] = RuhiMacConfig.desktopDefaultModes,
        backtick_inline_mode: String = "aux_ime",
        mount_extensions: Bool = true,
        enable_neural_reranker: Bool = !RuhiMacPaths.resolveNeuralModelPath().isEmpty,
        neural_reranker_lambda: Double = 4.5,
        neural_reranker_timeout_ms: Int = 35,
        neural_reranker_exe_path: String = RuhiMacPaths.resolveRerankerExecutablePath(),
        neural_reranker_model_path: String = RuhiMacPaths.resolveNeuralModelPath()
    ) {
        self.western_languages = western_languages
        self.halfwidth_punct_mode = halfwidth_punct_mode
        self.candidate_quick_key = candidate_quick_key
        self.tab_key_mode = tab_key_mode
        self.tilde_toggle_mode = tilde_toggle_mode
        self.shift_space_toggle_fullwidth = shift_space_toggle_fullwidth
        self.enable_mixed_english = enable_mixed_english
        self.initial_keyboard_mode = initial_keyboard_mode
        self.chinese_keyboard_mode = chinese_keyboard_mode
        self.variant_memory_enabled = variant_memory_enabled
        self.enable_recent_cache = enable_recent_cache
        self.variant_preset = variant_preset
        self.classical_mode = classical_mode
        self.punctuation_commit_mode = punctuation_commit_mode
        self.user_data_dir = user_data_dir
        self.enabled_keyboard_modes = enabled_keyboard_modes
        self.backtick_inline_mode = backtick_inline_mode
        self.mount_extensions = mount_extensions
        self.enable_neural_reranker = enable_neural_reranker
        self.neural_reranker_lambda = neural_reranker_lambda
        self.neural_reranker_timeout_ms = neural_reranker_timeout_ms
        self.neural_reranker_exe_path = neural_reranker_exe_path
        self.neural_reranker_model_path = neural_reranker_model_path
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let defaults = RuhiMacConfig()
        self.western_languages = try container.decodeIfPresent([String].self, forKey: .western_languages) ?? defaults.western_languages
        self.halfwidth_punct_mode = try container.decodeIfPresent(String.self, forKey: .halfwidth_punct_mode) ?? defaults.halfwidth_punct_mode
        self.candidate_quick_key = try container.decodeIfPresent(String.self, forKey: .candidate_quick_key) ?? defaults.candidate_quick_key
        self.tab_key_mode = try container.decodeIfPresent(String.self, forKey: .tab_key_mode) ?? defaults.tab_key_mode
        self.tilde_toggle_mode = try container.decodeIfPresent(String.self, forKey: .tilde_toggle_mode) ?? defaults.tilde_toggle_mode
        self.shift_space_toggle_fullwidth = try container.decodeIfPresent(Bool.self, forKey: .shift_space_toggle_fullwidth) ?? defaults.shift_space_toggle_fullwidth
        self.enable_mixed_english = try container.decodeIfPresent(Bool.self, forKey: .enable_mixed_english) ?? defaults.enable_mixed_english
        self.initial_keyboard_mode = try container.decodeIfPresent(String.self, forKey: .initial_keyboard_mode) ?? defaults.initial_keyboard_mode
        self.chinese_keyboard_mode = try container.decodeIfPresent(String.self, forKey: .chinese_keyboard_mode) ?? defaults.chinese_keyboard_mode
        self.variant_memory_enabled = try container.decodeIfPresent(Bool.self, forKey: .variant_memory_enabled) ?? defaults.variant_memory_enabled
        self.enable_recent_cache = try container.decodeIfPresent(Bool.self, forKey: .enable_recent_cache) ?? defaults.enable_recent_cache
        self.variant_preset = try container.decodeIfPresent(String.self, forKey: .variant_preset) ?? defaults.variant_preset
        self.classical_mode = try container.decodeIfPresent(String.self, forKey: .classical_mode) ?? defaults.classical_mode
        self.punctuation_commit_mode = try container.decodeIfPresent(String.self, forKey: .punctuation_commit_mode) ?? defaults.punctuation_commit_mode
        self.user_data_dir = try container.decodeIfPresent(String.self, forKey: .user_data_dir) ?? defaults.user_data_dir
        let decodedModes = try container.decodeIfPresent([String].self, forKey: .enabled_keyboard_modes) ?? defaults.enabled_keyboard_modes
        self.enabled_keyboard_modes = decodedModes.isEmpty ? defaults.enabled_keyboard_modes : decodedModes
        self.backtick_inline_mode = try container.decodeIfPresent(String.self, forKey: .backtick_inline_mode) ?? defaults.backtick_inline_mode
        self.mount_extensions = try container.decodeIfPresent(Bool.self, forKey: .mount_extensions) ?? defaults.mount_extensions
        self.enable_neural_reranker = try container.decodeIfPresent(Bool.self, forKey: .enable_neural_reranker) ?? defaults.enable_neural_reranker
        self.neural_reranker_lambda = try container.decodeIfPresent(Double.self, forKey: .neural_reranker_lambda) ?? defaults.neural_reranker_lambda
        self.neural_reranker_timeout_ms = try container.decodeIfPresent(Int.self, forKey: .neural_reranker_timeout_ms) ?? defaults.neural_reranker_timeout_ms
        self.neural_reranker_exe_path = try container.decodeIfPresent(String.self, forKey: .neural_reranker_exe_path) ?? defaults.neural_reranker_exe_path
        self.neural_reranker_model_path = try container.decodeIfPresent(String.self, forKey: .neural_reranker_model_path) ?? defaults.neural_reranker_model_path
    }

    public func toSessionConfigJson(dataDir: String) -> String {
        var normalized = self
        if normalized.user_data_dir.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            normalized.user_data_dir = RuhiMacPaths.userDataDirURL.path
        }
        if normalized.enabled_keyboard_modes.isEmpty {
            normalized.enabled_keyboard_modes = RuhiMacConfig.desktopDefaultModes
        }
        if normalized.neural_reranker_exe_path.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            normalized.neural_reranker_exe_path = RuhiMacPaths.resolveRerankerExecutablePath()
        }
        if normalized.neural_reranker_model_path.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let candidate = URL(fileURLWithPath: dataDir, isDirectory: true)
                .appendingPathComponent("rlnm_zh_tw.bin", isDirectory: false)
            if FileManager.default.fileExists(atPath: candidate.path) {
                normalized.neural_reranker_model_path = candidate.path
            } else {
                normalized.neural_reranker_model_path = RuhiMacPaths.resolveNeuralModelPath()
            }
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(normalized),
              let json = String(data: data, encoding: .utf8)
        else {
            return "{}"
        }
        return json
    }
}

/// Persistent JSON configuration store in `~/Library/Application Support/RuhI/config.json`.
public final class RuhiMacConfigStore {
    public static let configDidChangeNotification = Notification.Name("org.ruhos.ruhi.configDidChange")

    public static func load() -> RuhiMacConfig {
        let url = RuhiMacPaths.configFileURL
        guard let data = try? Data(contentsOf: url),
              let decoded = try? JSONDecoder().decode(RuhiMacConfig.self, from: data)
        else {
            return RuhiMacConfig()
        }
        return decoded
    }

    public static func save(_ config: RuhiMacConfig) throws {
        let fm = FileManager.default
        let dir = RuhiMacPaths.appSupportDir
        if !fm.fileExists(atPath: dir.path) {
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(config)
        try data.write(to: RuhiMacPaths.configFileURL, options: [.atomic])
        NotificationCenter.default.post(name: configDidChangeNotification, object: config)
    }
}

public extension String {
    /// Converts a Unicode scalar index from `ruhi-session` into a UTF-16 code-unit offset for `IMKTextInput` (`NSRange`).
    func utf16Offset(forScalarIndex scalarIndex: Int) -> Int {
        guard scalarIndex > 0 else { return 0 }
        let scalars = self.unicodeScalars
        var idx = scalars.startIndex
        var remaining = scalarIndex
        while remaining > 0 && idx < scalars.endIndex {
            idx = scalars.index(after: idx)
            remaining -= 1
        }
        return idx.utf16Offset(in: self)
    }
}
