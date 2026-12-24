import AppKit

/// A small animated icon next to the text cursor, for as long as voice input is on.
private final class CursorBadge {
    enum State: Int32 {
        case hidden = 0
        case listening = 1
        /// The LLM is at work.
        case thinking = 2
    }

    static let shared = CursorBadge()
    private static let size = 24.0

    private let icon = NSImageView()
    private let face = NSView()
    private let panel: NSPanel
    private let finder = DispatchQueue(label: "cursor-badge")
    private var timer: Timer?
    private var searching = false
    private var state = State.hidden

    private init() {
        let frame = NSRect(x: 0, y: 0, width: Self.size, height: Self.size)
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
        panel.contentView = face
    }

    func show(_ state: State) {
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
        var origin = NSPoint(x: anchor.maxX + 4, y: anchor.minY - Self.size - 2)
        if origin.y < area.minY { origin.y = anchor.maxY + 2 }
        origin.x = min(max(origin.x, area.minX), area.maxX - Self.size)
        origin.y = min(max(origin.y, area.minY), area.maxY - Self.size)
        panel.setFrameOrigin(origin)
        panel.orderFrontRegardless()
    }
}

@_cdecl("cursor_badge_show")
public func cursorBadgeShow(_ state: Int32) {
    DispatchQueue.main.async { CursorBadge.shared.show(.init(rawValue: state) ?? .hidden) }
}
