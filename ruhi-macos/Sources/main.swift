// SPDX-License-Identifier: Apache-2.0
import AppKit
import Foundation
import InputMethodKit

let ruhiBundleIdentifier = Bundle.main.bundleIdentifier ?? "org.ruhos.ruhi.inputmethod.RuhI"
let ruhiServer = IMKServer(name: "RuhI_1_Connection", bundleIdentifier: ruhiBundleIdentifier)

_ = ruhiServer
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
app.run()
