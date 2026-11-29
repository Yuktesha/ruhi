// SPDX-License-Identifier: Apache-2.0
import AppKit
import Foundation

private final class RuhiCandidateButton: NSButton {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool {
        true
    }
}

/// Floating non-activating candidate bar rendered with AppKit `NSVisualEffectView`.
public final class RuhiCandidatePanel: NSPanel {
    public static let shared = RuhiCandidatePanel()

    public var onSelectCandidate: ((Int32) -> Void)?

    private static let brandOrange = NSColor(calibratedRed: 0.918, green: 0.357, blue: 0.141, alpha: 1.0)
    private static let asdfLabels = ["A", "S", "D", "F", "G", "H", "J", "K", "L", ";"]
    private static let numLabels = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]

    private let effectView: NSVisualEffectView
    private let rootStack: NSStackView
    private let headerStack: NSStackView
    private let badgeLabel: NSTextField
    private let fullwidthLabel: NSTextField
    private let pageLabel: NSTextField
    private let preeditLabel: NSTextField
    private let candidatesStack: NSStackView

    private init() {
        let initialFrame = NSRect(x: 0, y: 0, width: 320, height: 64)
        self.effectView = NSVisualEffectView(frame: initialFrame)
        self.rootStack = NSStackView()
        self.headerStack = NSStackView()
        self.badgeLabel = NSTextField(labelWithString: "許")
        self.fullwidthLabel = NSTextField(labelWithString: "全")
        self.pageLabel = NSTextField(labelWithString: "1/1")
        self.preeditLabel = NSTextField(labelWithString: "")
        self.candidatesStack = NSStackView()

        super.init(
            contentRect: initialFrame,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )

        self.level = .popUpMenu
        self.isFloatingPanel = true
        self.hidesOnDeactivate = false
        self.becomesKeyOnlyIfNeeded = true
        self.backgroundColor = .clear
        self.isOpaque = false
        self.hasShadow = true
        self.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]

        setupViews()
    }

    private func setupViews() {
        effectView.material = .hudWindow
        effectView.blendingMode = .behindWindow
        effectView.state = .active
        effectView.wantsLayer = true
        effectView.layer?.cornerRadius = 10
        effectView.layer?.masksToBounds = true
        effectView.layer?.borderWidth = 0.5
        effectView.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.4).cgColor
        contentView = effectView

        rootStack.orientation = .vertical
        rootStack.alignment = .leading
        rootStack.spacing = 6
        rootStack.translatesAutoresizingMaskIntoConstraints = false
        rootStack.edgeInsets = NSEdgeInsets(top: 8, left: 10, bottom: 8, right: 10)
        effectView.addSubview(rootStack)

        NSLayoutConstraint.activate([
            rootStack.topAnchor.constraint(equalTo: effectView.topAnchor),
            rootStack.leadingAnchor.constraint(equalTo: effectView.leadingAnchor),
            rootStack.trailingAnchor.constraint(equalTo: effectView.trailingAnchor),
            rootStack.bottomAnchor.constraint(equalTo: effectView.bottomAnchor),
        ])

        badgeLabel.font = NSFont.systemFont(ofSize: 12, weight: .bold)
        badgeLabel.textColor = .white
        badgeLabel.backgroundColor = Self.brandOrange
        badgeLabel.drawsBackground = true
        badgeLabel.isBezeled = false
        badgeLabel.isEditable = false
        badgeLabel.alignment = .center
        badgeLabel.wantsLayer = true
        badgeLabel.layer?.cornerRadius = 5
        badgeLabel.layer?.masksToBounds = true
        badgeLabel.setContentHuggingPriority(.required, for: .horizontal)
        NSLayoutConstraint.activate([
            badgeLabel.widthAnchor.constraint(greaterThanOrEqualToConstant: 24),
            badgeLabel.heightAnchor.constraint(equalToConstant: 20),
        ])

        fullwidthLabel.font = NSFont.systemFont(ofSize: 11, weight: .semibold)
        fullwidthLabel.textColor = Self.brandOrange
        fullwidthLabel.backgroundColor = Self.brandOrange.withAlphaComponent(0.14)
        fullwidthLabel.drawsBackground = true
        fullwidthLabel.isBezeled = false
        fullwidthLabel.isEditable = false
        fullwidthLabel.alignment = .center
        fullwidthLabel.wantsLayer = true
        fullwidthLabel.layer?.cornerRadius = 4
        fullwidthLabel.layer?.masksToBounds = true
        NSLayoutConstraint.activate([
            fullwidthLabel.widthAnchor.constraint(greaterThanOrEqualToConstant: 20),
            fullwidthLabel.heightAnchor.constraint(equalToConstant: 18),
        ])

        pageLabel.font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        pageLabel.textColor = .secondaryLabelColor
        pageLabel.isEditable = false
        pageLabel.isBezeled = false
        pageLabel.drawsBackground = false

        headerStack.orientation = .horizontal
        headerStack.alignment = .centerY
        headerStack.spacing = 6
        headerStack.addArrangedSubview(badgeLabel)
        headerStack.addArrangedSubview(fullwidthLabel)
        headerStack.addArrangedSubview(pageLabel)

        preeditLabel.font = NSFont.systemFont(ofSize: 13, weight: .medium)
        preeditLabel.textColor = .labelColor
        preeditLabel.isEditable = false
        preeditLabel.isBezeled = false
        preeditLabel.drawsBackground = false
        preeditLabel.lineBreakMode = .byTruncatingMiddle

        candidatesStack.orientation = .horizontal
        candidatesStack.alignment = .centerY
        candidatesStack.spacing = 6

        rootStack.addArrangedSubview(headerStack)
        rootStack.addArrangedSubview(preeditLabel)
        rootStack.addArrangedSubview(candidatesStack)
    }

    public func update(snapshot: RuhiSessionSnapshot, caretRect: NSRect) {
        guard snapshot.show_candidates, !snapshot.candidates.isEmpty else {
            hide()
            return
        }

        badgeLabel.stringValue = " \(snapshot.mode_badge.isEmpty ? "許" : snapshot.mode_badge) "
        fullwidthLabel.isHidden = !snapshot.fullwidth_mode

        let total = snapshot.candidates.count
        let effPageSize = (snapshot.page_size > 0 && snapshot.page_size <= 10) ? snapshot.page_size : 9
        let clampedIdx = max(0, min(snapshot.candidate_idx, total - 1))
        let currentPage = clampedIdx / effPageSize
        let totalPages = max(1, (total + effPageSize - 1) / effPageSize)
        pageLabel.stringValue = "\(currentPage + 1)/\(totalPages)"

        let trimmedPreedit = snapshot.preedit.trimmingCharacters(in: .whitespacesAndNewlines)
        preeditLabel.isHidden = trimmedPreedit.isEmpty
        preeditLabel.stringValue = trimmedPreedit

        for subview in candidatesStack.arrangedSubviews {
            candidatesStack.removeArrangedSubview(subview)
            subview.removeFromSuperview()
        }

        let pageStart = currentPage * effPageSize
        let pageEnd = min(total, pageStart + effPageSize)
        let labels = (snapshot.quick_key_mode == "asdf") ? Self.asdfLabels : Self.numLabels

        for globalIdx in pageStart..<pageEnd {
            let localIdx = globalIdx - pageStart
            let keyLabel = localIdx < labels.count ? labels[localIdx] : "\(localIdx + 1)"
            let candText = snapshot.candidates[globalIdx]
            let isSelected = (globalIdx == clampedIdx)
            let button = makeCandidateChip(
                keyLabel: keyLabel,
                candidate: candText,
                globalIndex: globalIdx,
                isSelected: isSelected
            )
            candidatesStack.addArrangedSubview(button)
        }

        effectView.layoutSubtreeIfNeeded()
        let fitted = rootStack.fittingSize
        let targetSize = NSSize(width: max(140, ceil(fitted.width)), height: max(48, ceil(fitted.height)))
        setContentSize(targetSize)
        positionNearCaret(caretRect, panelSize: targetSize)
        orderFrontRegardless()
    }

    public func hide() {
        orderOut(nil)
    }

    private func makeCandidateChip(
        keyLabel: String,
        candidate: String,
        globalIndex: Int,
        isSelected: Bool
    ) -> NSButton {
        let button = RuhiCandidateButton(frame: .zero)
        button.tag = globalIndex
        button.target = self
        button.action = #selector(candidateClicked(_:))
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = 6
        button.layer?.masksToBounds = true
        button.contentTintColor = isSelected ? .white : .labelColor

        if isSelected {
            button.layer?.backgroundColor = Self.brandOrange.cgColor
        } else {
            button.layer?.backgroundColor = NSColor.labelColor.withAlphaComponent(0.08).cgColor
        }

        let title = NSMutableAttributedString()
        let keyColor: NSColor = isSelected ? NSColor.white.withAlphaComponent(0.88) : .secondaryLabelColor
        let textColor: NSColor = isSelected ? .white : .labelColor
        title.append(NSAttributedString(
            string: " \(keyLabel). ",
            attributes: [
                .font: NSFont.monospacedSystemFont(ofSize: 12, weight: .medium),
                .foregroundColor: keyColor,
            ]
        ))
        title.append(NSAttributedString(
            string: "\(candidate) ",
            attributes: [
                .font: NSFont.systemFont(ofSize: 15, weight: isSelected ? .semibold : .regular),
                .foregroundColor: textColor,
            ]
        ))
        button.attributedTitle = title
        button.sizeToFit()
        var frame = button.frame
        frame.size.height = max(28, frame.size.height + 6)
        frame.size.width = frame.size.width + 6
        button.frame = frame
        NSLayoutConstraint.activate([
            button.heightAnchor.constraint(equalToConstant: 28),
            button.widthAnchor.constraint(greaterThanOrEqualToConstant: frame.size.width),
        ])
        return button
    }

    @objc private func candidateClicked(_ sender: NSButton) {
        onSelectCandidate?(Int32(sender.tag))
    }

    private func positionNearCaret(_ caretRect: NSRect, panelSize: NSSize) {
        let screen = NSScreen.screens.first(where: { $0.frame.contains(caretRect.origin) })
            ?? NSScreen.main
            ?? NSScreen.screens.first
        let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)

        let margin: CGFloat = 6
        var originX = caretRect.minX
        var originY = caretRect.minY - panelSize.height - margin

        if originY < visible.minY {
            originY = caretRect.maxY + margin
        }
        originY = max(visible.minY, min(originY, visible.maxY - panelSize.height))
        originX = max(visible.minX, min(originX, visible.maxX - panelSize.width))

        setFrameOrigin(NSPoint(x: originX, y: originY))
    }
}
