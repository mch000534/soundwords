import AppKit

/// What the user does with the Control key alone. The numbers are known to `typing.rs`.
private enum Gesture: Int32 {
    case tapped = 0
    case held = 1
    case letGo = 2
    /// Another key followed, so that it was a shortcut such as Control-C after all.
    case abandoned = 3
}

/// Tells when the Control key is used by itself, in any app. It learns that other keys were pressed, but
/// not which ones.
private final class ControlKey {
    static let shared = ControlKey()
    /// Held for longer than this, it is no longer a tap.
    private static let hold = 0.3

    var report: (@convention(c) (Int32) -> Void)?
    private var monitors: [Any] = []
    private var trust: Timer?
    private var trusted = false
    /// When Control went down, as long as nothing else has been pressed with it.
    private var down: TimeInterval?
    private var holding: Timer?
    private var held = false
    private var modifiers: NSEvent.ModifierFlags = []

    func watch(_ on: Bool) {
        trust?.invalidate()
        trust = nil
        listen(false)
        guard on else { return }
        // macOS sends no events to a monitor that was made before the user gave permission.
        let timer = Timer(timeInterval: 2, repeats: true) { [weak self] _ in self?.check() }
        timer.tolerance = 1
        RunLoop.main.add(timer, forMode: .common)
        trust = timer
        trusted = false
        check()
    }

    private func check() {
        let now = AXIsProcessTrusted()
        if now != trusted { listen(now) }
        trusted = now
    }

    private func listen(_ on: Bool) {
        monitors.forEach(NSEvent.removeMonitor)
        monitors = []
        abandon()
        modifiers = []
        guard on else { return }
        let elsewhere = NSEvent.addGlobalMonitorForEvents(matching: .flagsChanged) { [weak self] in self?.changed($0) }
        let here = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { [weak self] event in
            self?.changed(event)
            return event
        }
        monitors = [elsewhere, here].compactMap { $0 }
    }

    private func changed(_ event: NSEvent) {
        let before = modifiers
        modifiers = event.modifierFlags.intersection([.command, .control, .option, .shift, .function])
        if modifiers == .control, before.isEmpty {
            down = ProcessInfo.processInfo.systemUptime
            let timer = Timer(timeInterval: Self.hold, repeats: false) { [weak self] _ in self?.keep() }
            RunLoop.main.add(timer, forMode: .common)
            holding = timer
        } else if modifiers.isEmpty, down != nil {
            if disturbed() { return abandon() }
            let gesture = held ? Gesture.letGo : .tapped
            reset()
            report?(gesture.rawValue)
        } else if !modifiers.isEmpty, modifiers != .control {
            abandon()
        }
    }

    /// Control is still down.
    private func keep() {
        if disturbed() { return abandon() }
        if !held {
            held = true
            report?(Gesture.held.rawValue)
        }
        let timer = Timer(timeInterval: 0.05, repeats: false) { [weak self] _ in self?.keep() }
        RunLoop.main.add(timer, forMode: .common)
        holding = timer
    }

    /// Whether anything else was pressed since Control went down.
    private func disturbed() -> Bool {
        guard let down else { return true }
        let now = ProcessInfo.processInfo.systemUptime
        return [CGEventType.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel].contains { type in
            let last = now - CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: type)
            // Not a key that this app has pressed itself, to paste the previous phrase.
            return last > down && !(type == .keyDown && abs(last - lastPress) < 0.05)
        }
    }

    private func abandon() {
        let wasHeld = held
        reset()
        if wasHeld { report?(Gesture.abandoned.rawValue) }
    }

    private func reset() {
        holding?.invalidate()
        holding = nil
        down = nil
        held = false
    }
}

/// Reports, on the main thread, what the user does with the Control key alone.
@_cdecl("control_key_watch")
public func controlKeyWatch(_ on: Bool, _ report: @escaping @convention(c) (Int32) -> Void) {
    DispatchQueue.main.async {
        ControlKey.shared.report = report
        ControlKey.shared.watch(on)
    }
}
