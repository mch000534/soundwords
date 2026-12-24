import AppKit

/// Asks `allowed` before macOS ends the app, as with Cmd-Q, the Dock or logging out. The app's delegate
/// belongs to tao, which does not have this question.
@_cdecl("watch_quit")
public func watchQuit(_ allowed: @escaping @convention(c) () -> Bool) {
    MainActor.assumeIsolated {
        guard let delegate = NSApp.delegate, let type = object_getClass(delegate) else { return }
        let answer: @convention(block) (AnyObject, AnyObject) -> UInt = { _, _ in
            (allowed() ? NSApplication.TerminateReply.terminateNow : .terminateCancel).rawValue
        }
        let question = #selector(NSApplicationDelegate.applicationShouldTerminate(_:))
        class_addMethod(type, question, imp_implementationWithBlock(answer), "Q@:@")
        // AppKit may only look at what a delegate can answer when it is set.
        NSApp.delegate = nil
        NSApp.delegate = delegate
    }
}

/// Returns which of the three buttons was chosen, from 0. Escape chooses the last one.
@_cdecl("ask_to_save")
public func askToSave(
    _ question: UnsafePointer<CChar>, _ explanation: UnsafePointer<CChar>, _ save: UnsafePointer<CChar>,
    _ discard: UnsafePointer<CChar>, _ cancel: UnsafePointer<CChar>
) -> Int32 {
    let texts = [question, explanation, save, discard, cancel].map { String(cString: $0) }
    return MainActor.assumeIsolated {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = texts[0]
        alert.informativeText = texts[1]
        for title in texts[2...] { alert.addButton(withTitle: title) }
        alert.buttons[1].hasDestructiveAction = true
        alert.buttons[2].keyEquivalent = "\u{1b}"
        NSApp.activate()
        return Int32(alert.runModal().rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue)
    }
}
