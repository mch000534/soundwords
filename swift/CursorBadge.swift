import AppKit

/// An animated icon next to the text cursor for as long as voice input is on, followed by its status and
/// what is being said.
private final class CursorBadge {
    enum State: Int32 {
        case hidden = 0
        case listening = 1
        /// The LLM is at work.
        case thinking = 2
    }

    static let shared = CursorBadge()
    private static let size = 24.0
    /// Between the icon and the edge.
    private static let margin = 5.0
    private static let widest = 440.0

    private let icon = NSImageView()
    private let face = NSView()
    private let status = NSTextField(labelWithString: "")
    private let speech = NSTextField(labelWithString: "")
    private let pill = NSView()
    private let panel: NSPanel
    private let finder = DispatchQueue(label: "cursor-badge")
    private var timer: Timer?
    private var searching = false
    private var state = State.hidden

    private init() {
        let frame = NSRect(x: 0, y: 0, width: Self.size, height: Self.size)
        // Voice input is on in someone else's app, whose appearance need not match.
        let dark = NSColor(srgbRed: 0.08, green: 0.086, blue: 0.11, alpha: 0.94)
        panel = NSPanel(
            contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.ignoresMouseEvents = true
        panel.hidesOnDeactivate = false
        panel.level = .statusBar
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        face.frame = frame
        face.wantsLayer = true
        face.layer?.cornerRadius = Self.size / 2
        icon.frame = frame
        icon.imageAlignment = .alignCenter
        icon.contentTintColor = .white
        face.addSubview(icon)
        speech.font = .systemFont(ofSize: 14, weight: .medium)
        speech.textColor = .white
        // What was said last is at the end.
        speech.lineBreakMode = .byTruncatingHead
        status.lineBreakMode = .byTruncatingTail
        for label in [status, speech] { label.usesSingleLineMode = true }
        pill.wantsLayer = true
        pill.layer?.backgroundColor = dark.cgColor
        pill.layer?.cornerRadius = Self.size / 2 + Self.margin
        for view in [face, status, speech] { pill.addSubview(view) }
        panel.contentView = pill
    }

    func show(_ state: State, title: String, hint: String, text: String) {
        if state != .hidden { write(title: title, hint: hint, text: text) }
        guard state != self.state else { return }
        self.state = state
        guard state != .hidden else {
            timer?.invalidate()
            timer = nil
            panel.orderOut(nil)
            icon.removeAllSymbolEffects()
            return
        }
        let thinking = state == .thinking
        let symbol = NSImage(systemSymbolName: thinking ? "sparkles" : "waveform", accessibilityDescription: nil)
        icon.image = symbol?.withSymbolConfiguration(.init(pointSize: 12, weight: .bold))
        face.layer?.backgroundColor = (thinking ? NSColor.systemPurple : .systemRed).cgColor
        icon.removeAllSymbolEffects()
        if thinking {
            icon.addSymbolEffect(.pulse, options: .repeating)
        } else {
            icon.addSymbolEffect(.variableColor.iterative, options: .repeating)
        }
        if timer == nil {
            let timer = Timer(timeInterval: 0.1, repeats: true) { [weak self] _ in self?.follow() }
            RunLoop.main.add(timer, forMode: .common)
            self.timer = timer
            follow()
        }
    }

    private func write(title: String, hint: String, text: String) {
        let line = NSMutableAttributedString(
            string: title,
            attributes: [.font: NSFont.systemFont(ofSize: 12, weight: .semibold), .foregroundColor: NSColor.white])
        line.append(
            NSAttributedString(
                string: "  " + hint,
                attributes: [
                    .font: NSFont.systemFont(ofSize: 12), .foregroundColor: NSColor.white.withAlphaComponent(0.65),
                ]))
        guard line != status.attributedStringValue || text != speech.stringValue else { return }
        status.attributedStringValue = line
        speech.stringValue = text
        speech.isHidden = text.isEmpty

        let (margin, size) = (Self.margin, Self.size)
        let (first, second) = (status.intrinsicContentSize, speech.intrinsicContentSize)
        // Labels wrap when they are exactly as wide as their text.
        let longest: CGFloat = text.isEmpty ? first.width : max(first.width, second.width)
        let width: CGFloat = min(longest.rounded(.up) + 4, Self.widest)
        let below = text.isEmpty ? 0 : ceil(second.height) + 3
        let left = margin + size + 7
        let height = size + margin * 2 + below
        face.setFrameOrigin(NSPoint(x: margin, y: height - margin - size))
        status.frame = NSRect(
            x: left, y: height - margin - (size + first.height) / 2, width: width, height: first.height)
        speech.frame = NSRect(x: left, y: margin + 3, width: width, height: second.height)
        // Grows downwards, away from the line being typed.
        let top = panel.frame.maxY
        panel.setFrame(
            NSRect(x: panel.frame.minX, y: top - height, width: left + width + 10, height: height), display: true)
        panel.invalidateShadow()
    }

    private func follow() {
        // Asking takes a while if the other app is slow to answer.
        guard !searching else { return }
        searching = true
        finder.async {
            let cursor = textCursor()
            DispatchQueue.main.async {
                self.searching = false
                if self.state != .hidden { self.place(cursor) }
            }
        }
    }

    private func place(_ cursor: CGRect?) {
        guard let primary = NSScreen.screens.first else { return }
        // Accessibility measures from the top of the first screen, and AppKit from its bottom.
        let flipped = cursor.map {
            NSRect(x: $0.minX, y: primary.frame.maxY - $0.maxY, width: $0.width, height: $0.height)
        }
        let onScreen = flipped.flatMap { rect in
            NSScreen.screens.contains { $0.frame.intersects(rect.insetBy(dx: -1, dy: -1)) } ? rect : nil
        }
        // Some apps do not tell where the text cursor is. The mouse is the next best place.
        let mouse = NSEvent.mouseLocation
        let anchor = onScreen ?? NSRect(x: mouse.x + 10, y: mouse.y - 18, width: 0, height: 18)
        let screen = NSScreen.screens.first { $0.frame.contains(NSPoint(x: anchor.midX, y: anchor.midY)) } ?? primary
        let area = screen.visibleFrame
        let size = panel.frame.size
        var origin = NSPoint(x: anchor.maxX + 4, y: anchor.minY - size.height - 4)
        if origin.y < area.minY { origin.y = anchor.maxY + 4 }
        origin.x = min(max(origin.x, area.minX), area.maxX - size.width)
        origin.y = min(max(origin.y, area.minY), area.maxY - size.height)
        panel.setFrameOrigin(origin)
        panel.orderFrontRegardless()
    }
}

@_cdecl("cursor_badge_show")
public func cursorBadgeShow(
    _ state: Int32, _ title: UnsafePointer<CChar>, _ hint: UnsafePointer<CChar>, _ text: UnsafePointer<CChar>
) {
    let (title, hint, text) = (String(cString: title), String(cString: hint), String(cString: text))
    DispatchQueue.main.async {
        CursorBadge.shared.show(.init(rawValue: state) ?? .hidden, title: title, hint: hint, text: text)
    }
}
