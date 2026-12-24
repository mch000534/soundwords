import AppKit
import Carbon.HIToolbox

/// Whether macOS lets the app type into other apps. Can ask the user, who decides in System Settings.
@_cdecl("text_input_allowed")
public func textInputAllowed(_ ask: Bool) -> Bool {
    AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": ask] as CFDictionary)
}

/// Whether the cursor is in a password field.
@_cdecl("text_input_secret")
public func textInputSecret() -> Bool {
    if IsSecureEventInputEnabled() { return true }
    let system = AXUIElementCreateSystemWide()
    // An app that hangs must not hold this one up.
    AXUIElementSetMessagingTimeout(system, 0.3)
    var focused: CFTypeRef?
    guard AXUIElementCopyAttributeValue(system, kAXFocusedUIElementAttribute as CFString, &focused) == .success,
        let focused, CFGetTypeID(focused) == AXUIElementGetTypeID()
    else { return false }
    var subrole: CFTypeRef?
    AXUIElementCopyAttributeValue(focused as! AXUIElement, kAXSubroleAttribute as CFString, &subrole)
    return subrole as? String == kAXSecureTextFieldSubrole
}

/// The app the user is working in, or 0.
@_cdecl("text_input_app")
public func textInputApp() -> Int32 {
    NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
}

/// Seconds since the user last pressed a key or clicked. Keys that are sent by apps do not count.
@_cdecl("text_input_untouched")
public func textInputUntouched() -> Double {
    [CGEventType.keyDown, .leftMouseDown]
        .map { CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: $0) }
        .min()!
}

@_cdecl("text_input_copy")
public func textInputCopy(_ text: UnsafePointer<CChar>) {
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(String(cString: text), forType: .string)
}

/// Hands out the text when an app pastes it, and so knows whether one did.
private final class Offer: NSObject, NSPasteboardItemDataProvider {
    let text: String
    private(set) var taken = false

    init(_ text: String) { self.text = text }

    func pasteboard(
        _ pasteboard: NSPasteboard?, item: NSPasteboardItem, provideDataForType type: NSPasteboard.PasteboardType
    ) {
        item.setString(text, forType: type)
        taken = true
    }
}

/// A copy of what is on the clipboard, in every format it is offered in.
private func contents(of pasteboard: NSPasteboard) -> [NSPasteboardItem]? {
    let items = pasteboard.pasteboardItems ?? []
    let copies = items.map { item in
        let copy = NSPasteboardItem()
        for type in item.types {
            if let data = item.data(forType: type) { copy.setData(data, forType: type) }
        }
        return copy
    }
    // macOS can keep an app from reading the clipboard, and then it could not be put back.
    let unreadable = zip(items, copies).contains { !$0.types.isEmpty && $1.types.isEmpty }
    let hidden = items.isEmpty && !(pasteboard.types ?? []).isEmpty
    return unreadable || hidden ? nil : copies
}

/// The key that types "v", which is not in the same place on every keyboard layout.
private func pasteKey() -> CGKeyCode {
    let standard = CGKeyCode(kVK_ANSI_V)
    guard let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource()?.takeRetainedValue(),
        let property = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
    else { return standard }
    let layout = Unmanaged<CFData>.fromOpaque(property).takeUnretainedValue() as Data
    return layout.withUnsafeBytes { bytes in
        let layout = bytes.bindMemory(to: UCKeyboardLayout.self).baseAddress!
        let command = UInt32(cmdKey >> 8)
        for key in [standard] + (0..<128).map({ CGKeyCode($0) }) {
            var dead: UInt32 = 0
            var length = 0
            var characters = [UniChar](repeating: 0, count: 4)
            UCKeyTranslate(
                layout, key, UInt16(kUCKeyActionDown), command, UInt32(LMGetKbdType()),
                OptionBits(kUCKeyTranslateNoDeadKeysMask), &dead, 4, &length, &characters)
            if length == 1, characters[0] == UniChar(UInt8(ascii: "v")) { return key }
        }
        return standard
    }
}

private enum Outcome: Int32 {
    case done = 0
    case notAllowed = 1
    case secret = 2
    case otherApp = 3
    case clipboardUnreadable = 4
    case notTaken = 5
}

/// Pastes text at the cursor of the given app, then puts the clipboard back as it was.
/// Blocks for up to a few seconds and needs the main thread meanwhile, so call it on another one.
@_cdecl("text_input_paste")
public func textInputPaste(_ text: UnsafePointer<CChar>, _ app: Int32) -> Int32 {
    let offer = Offer(String(cString: text))
    return paste(offer, app).rawValue
}

private func paste(_ offer: Offer, _ app: Int32) -> Outcome {
    guard textInputAllowed(false) else { return .notAllowed }
    // Keys of the shortcut that are still down would turn the paste into another shortcut.
    let held: CGEventFlags = [.maskCommand, .maskControl, .maskAlternate, .maskShift]
    for _ in 0..<100 where !CGEventSource.flagsState(.combinedSessionState).isDisjoint(with: held) {
        usleep(20_000)
    }
    if textInputSecret() { return .secret }
    guard DispatchQueue.main.sync(execute: textInputApp) == app else { return .otherApp }

    let pasteboard = NSPasteboard.general
    var saved: [NSPasteboardItem] = []
    var change = 0
    var key = CGKeyCode(kVK_ANSI_V)
    let readable = DispatchQueue.main.sync {
        guard let copies = contents(of: pasteboard) else { return false }
        saved = copies
        key = pasteKey()
        // Not to be synced to other devices, nor kept by clipboard managers.
        pasteboard.prepareForNewContents(with: .currentHostOnly)
        let item = NSPasteboardItem()
        item.setData(Data(), forType: .init("org.nspasteboard.TransientType"))
        item.setData(Data(), forType: .init("org.nspasteboard.ConcealedType"))
        item.setDataProvider(offer, forTypes: [.string])
        pasteboard.writeObjects([item])
        change = pasteboard.changeCount
        return true
    }
    guard readable else { return .clipboardUnreadable }

    let source = CGEventSource(stateID: .privateState)
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: down)
        event?.flags = .maskCommand
        event?.post(tap: .cghidEventTap)
    }
    // Long enough for a slow app to finish reading once it has started.
    for wait in 0..<60 {
        usleep(50_000)
        if wait >= 8, DispatchQueue.main.sync(execute: { offer.taken }) { break }
    }
    return DispatchQueue.main.sync {
        let taken = offer.taken
        // Whatever the user has copied in the meantime stays.
        if pasteboard.changeCount == change {
            pasteboard.clearContents()
            if !saved.isEmpty { pasteboard.writeObjects(saved) }
        }
        return taken ? .done : .notTaken
    }
}
