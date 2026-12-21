// SPDX-License-Identifier: Apache-2.0
import Foundation

/// Snapshot returned by the RuhI cross-platform input session core.
public struct RuhiSessionSnapshot: Codable, Sendable {
    public let action: String
    public let ui_mode: String
    public let keyboard_mode: String
    public let mode_badge: String
    public let fullwidth_mode: Bool
    public let has_buffer: Bool
    public let show_candidates: Bool
    public let quick_select_active: Bool
    public let quick_key_mode: String
    public let preedit: String
    public let composed: String
    public let cursor_pos: Int
    public let selection_start: Int32
    public let selection_end: Int32
    public let candidates: [String]
    public let candidate_idx: Int
    public let page_size: Int
    public let committed_chunk: String
}

/// Thread-safe Swift wrapper over `ruhi_session.h` C-ABI.
public final class RuhiSessionBridge {
    private let lock = NSLock()
    private var handle: OpaquePointer?
    private let decoder = JSONDecoder()

    public init?(dataDir: String, configJson: String = "{}") {
        let created = dataDir.withCString { dirPtr in
            configJson.withCString { cfgPtr in
                ruhi_session_create(dirPtr, cfgPtr)
            }
        }
        guard let created else {
            return nil
        }
        self.handle = created
    }

    deinit {
        close()
    }

    public func close() {
        lock.lock()
        defer { lock.unlock() }
        if let handle {
            ruhi_session_destroy(handle)
            self.handle = nil
        }
    }

    @discardableResult
    public func applyConfig(_ configJson: String) -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            configJson.withCString { cfgPtr in
                ruhi_session_apply_config(handle, cfgPtr)
            }
        }
    }

    public func processKey(_ keyStr: String) -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            keyStr.withCString { keyPtr in
                ruhi_session_process_key_str(handle, keyPtr)
            }
        }
    }

    public func toggleMode() -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            ruhi_session_toggle_mode(handle)
        }
    }

    public func cycleMode(forward: Bool = true) -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            ruhi_session_cycle_mode(handle, forward ? 1 : 0)
        }
    }

    public func toggleFullwidth() -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            ruhi_session_toggle_fullwidth(handle)
        }
    }

    public func selectCandidate(index: Int32) -> RuhiSessionSnapshot? {
        guard index >= 0 else { return nil }
        return callAndDecode { handle in
            ruhi_session_select_candidate(handle, index)
        }
    }

    public func commitAll() -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            ruhi_session_commit_all(handle)
        }
    }

    public func reset() -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            ruhi_session_reset(handle)
        }
    }

    public func getState() -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            ruhi_session_get_state(handle)
        }
    }

    public func setKeyboardMode(_ mode: String) -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            mode.withCString { modePtr in
                ruhi_session_set_keyboard_mode(handle, modePtr)
            }
        }
    }

    public func insertDirectText(_ text: String) -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            text.withCString { textPtr in
                ruhi_session_insert_direct_text(handle, textPtr)
            }
        }
    }

    public func setCursorPos(_ pos: Int32) -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            ruhi_session_set_cursor_pos(handle, pos)
        }
    }

    @discardableResult
    public func setSurroundingPrefix(_ prefix: String) -> RuhiSessionSnapshot? {
        callAndDecode { handle in
            prefix.withCString { prefixPtr in
                ruhi_session_set_surrounding_prefix(handle, prefixPtr)
            }
        }
    }

    private func callAndDecode(
        _ body: (OpaquePointer) -> UnsafeMutablePointer<CChar>?
    ) -> RuhiSessionSnapshot? {
        lock.lock()
        defer { lock.unlock() }
        guard let handle else { return nil }
        guard let rawPtr = body(handle) else { return nil }
        defer { ruhi_session_free_string(rawPtr) }
        let jsonString = String(cString: rawPtr)
        guard let data = jsonString.data(using: .utf8) else { return nil }
        return try? decoder.decode(RuhiSessionSnapshot.self, from: data)
    }
}
