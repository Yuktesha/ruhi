// SPDX-License-Identifier: Apache-2.0
import AppKit
import Foundation

/// High-level action produced by translating a macOS `NSEvent` into a RuhI session command.
public enum RuhiMappedAction: Equatable, Sendable {
    case passThrough
    case toggleMode
    case cycleMode(forward: Bool)
    case toggleFullwidth
    case key(String)
}

/// Platform-independent key input snapshot extracted safely from `NSEvent` (never reads `.characters` on `flagsChanged`).
public struct RuhiKeyInput: Equatable, Sendable {
    public let isFlagsChanged: Bool
    public let keyCode: UInt16
    public let modifierFlags: NSEvent.ModifierFlags
    public let characters: String
    public let charactersIgnoringModifiers: String

    public init(
        isFlagsChanged: Bool = false,
        keyCode: UInt16,
        modifierFlags: NSEvent.ModifierFlags = [],
        characters: String = "",
        charactersIgnoringModifiers: String = ""
    ) {
        self.isFlagsChanged = isFlagsChanged
        self.keyCode = keyCode
        self.modifierFlags = modifierFlags
        self.characters = characters
        self.charactersIgnoringModifiers = charactersIgnoringModifiers
    }

    public init(event: NSEvent) {
        self.isFlagsChanged = (event.type == .flagsChanged)
        self.keyCode = event.keyCode
        self.modifierFlags = event.modifierFlags
        if event.type == .keyDown || event.type == .keyUp {
            self.characters = event.characters ?? ""
            self.charactersIgnoringModifiers = event.charactersIgnoringModifiers ?? ""
        } else {
            self.characters = ""
            self.charactersIgnoringModifiers = ""
        }
    }
}

/// Translates macOS keyboard events into `ruhi-session` key strings and mode actions.
public enum RuhiKeyMapper {
    private static let capsLockKeyCode: UInt16 = 57
    private static let returnKeyCode: UInt16 = 36
    private static let keypadEnterKeyCode: UInt16 = 76
    private static let tabKeyCode: UInt16 = 48
    private static let spaceKeyCode: UInt16 = 49
    private static let backSpaceKeyCode: UInt16 = 51
    private static let escapeKeyCode: UInt16 = 53
    private static let homeKeyCode: UInt16 = 115
    private static let pageUpKeyCode: UInt16 = 116
    private static let forwardDeleteKeyCode: UInt16 = 117
    private static let endKeyCode: UInt16 = 119
    private static let pageDownKeyCode: UInt16 = 121
    private static let leftArrowKeyCode: UInt16 = 123
    private static let rightArrowKeyCode: UInt16 = 124
    private static let downArrowKeyCode: UInt16 = 125
    private static let upArrowKeyCode: UInt16 = 126

    private static let numpadKeyCodeMap: [UInt16: String] = [
        65: ".",
        67: "*",
        69: "+",
        75: "/",
        78: "-",
        81: "=",
        82: "0",
        83: "1",
        84: "2",
        85: "3",
        86: "4",
        87: "5",
        88: "6",
        89: "7",
        91: "8",
        92: "9",
    ]

    public static func map(
        _ input: RuhiKeyInput,
        hasBuffer: Bool,
        fullwidthMode: Bool = false,
        isEnglishMode: Bool = false
    ) -> RuhiMappedAction {
        let flags = input.modifierFlags
        let hasCommand = flags.contains(.command)
        let hasOption = flags.contains(.option)
        let hasFunction = flags.contains(.function)
        let hasControl = flags.contains(.control)
        let hasShift = flags.contains(.shift)

        if input.isFlagsChanged {
            if hasCommand || hasOption || hasFunction {
                return .passThrough
            }
            guard input.keyCode == capsLockKeyCode else {
                return .passThrough
            }
            if hasControl && !hasShift {
                return .cycleMode(forward: true)
            }
            if hasShift && !hasControl {
                return .cycleMode(forward: false)
            }
            if !hasControl && !hasShift {
                return .toggleMode
            }
            return .passThrough
        }

        // Preserve system / macOS app shortcuts (Cmd, Option, Fn, Control).
        if hasCommand || hasOption || hasFunction {
            return .passThrough
        }

        if hasControl {
            return .passThrough
        }

        // Shift + Space toggles halfwidth/fullwidth punctuation & characters.
        if (input.keyCode == spaceKeyCode || input.charactersIgnoringModifiers == " " || input.characters == " ")
            && hasShift
        {
            return .toggleFullwidth
        }

        switch input.keyCode {
        case returnKeyCode, keypadEnterKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key(hasShift ? "Shift+Return" : "Return")

        case backSpaceKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key(hasShift ? "Shift+BackSpace" : "BackSpace")

        case forwardDeleteKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key("Delete")

        case escapeKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key("Escape")

        case tabKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key(hasShift ? "Shift+Tab" : "Tab")

        case spaceKeyCode:
            if !hasBuffer && !fullwidthMode {
                return .passThrough
            }
            return .key("Space")

        case leftArrowKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key(hasShift ? "Shift+Left" : "Left")

        case rightArrowKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key(hasShift ? "Shift+Right" : "Right")

        case downArrowKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key(hasShift ? "Shift+Down" : "Down")

        case upArrowKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key("Up")

        case homeKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key(hasShift ? "Shift+Home" : "Home")

        case endKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key(hasShift ? "Shift+End" : "End")

        case pageUpKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key("PageUp")

        case pageDownKeyCode:
            guard hasBuffer else { return .passThrough }
            return .key("PageDown")

        default:
            break
        }

        if let numpad = numpadKeyCodeMap[input.keyCode] {
            return .key(numpad)
        }

        // Single printable ASCII (0x20...0x7E) using `characters` so Shift symbols (!, @, _, :, ?, ~, `) arrive intact.
        if input.characters.unicodeScalars.count == 1,
           let scalar = input.characters.unicodeScalars.first,
           scalar.value >= 0x20 && scalar.value <= 0x7E
        {
            if scalar.value == 0x20 {
                if !hasBuffer && !fullwidthMode {
                    return .passThrough
                }
                return .key("Space")
            }
            var chStr = input.characters
            // When macOS CapsLock LED is on without Shift in non-English modes, normalize A-Z to lowercase
            // so Chinese/Japanese/Korean/shape phonetic codes don't accidentally enter mixed-English mode.
            if flags.contains(.capsLock) && !hasShift && !isEnglishMode,
               scalar.value >= 0x41 && scalar.value <= 0x5A
            {
                chStr = chStr.lowercased()
            }
            return .key(chStr)
        }

        return .passThrough
    }
}
