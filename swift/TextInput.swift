import AppKit
import Carbon.HIToolbox

/// Whether macOS lets the app type into other apps. Can ask the user, who decides in System Settings.
@_cdecl("text_input_allowed")
public func textInputAllowed(_ ask: Bool) -> Bool {
    AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": ask] as CFDictionary)
}

private func value(_ attribute: String, of element: AXUIElement) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success ? value : nil
}

/// What the user would type into, as far as the app tells.
private func focusedElement() -> AXUIElement? {
    let system = AXUIElementCreateSystemWide()
    // An app that hangs must not hold this one up.
    AXUIElementSetMessagingTimeout(system, 0.3)
    guard let focused = value(kAXFocusedUIElementAttribute, of: system),
        CFGetTypeID(focused) == AXUIElementGetTypeID()
    else { return nil }
    return (focused as! AXUIElement)
}

/// Whether the cursor is in a password field.
@_cdecl("text_input_secret")
public func textInputSecret() -> Bool {
    if IsSecureEventInputEnabled() { return true }
    guard let focused = focusedElement() else { return false }
    return value(kAXSubroleAttribute, of: focused) as? String == kAXSecureTextFieldSubrole
}

/// The app the user is working in, or 0.
@_cdecl("text_input_app")
public func textInputApp() -> Int32 {
    NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
}

/// Seconds since the user last pressed a key or clicked.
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

/// The key that types a letter, which is not in the same place on every keyboard layout.
private func key(typing letter: Character, usually standard: Int) -> CGKeyCode {
    let standard = CGKeyCode(standard)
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
            if length == 1, characters[0] == letter.utf16.first { return key }
        }
        return standard
    }
}

/// Presses a key together with Command. Keys of the shortcut that are still down would turn that into
/// another shortcut, so call `waitForKeys` first.
private func press(_ key: CGKeyCode) {
    let source = CGEventSource(stateID: .privateState)
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: down)
        event?.flags = .maskCommand
        event?.post(tap: .cghidEventTap)
    }
}

private func waitForKeys() {
    let held: CGEventFlags = [.maskCommand, .maskControl, .maskAlternate, .maskShift]
    for _ in 0..<100 where !CGEventSource.flagsState(.combinedSessionState).isDisjoint(with: held) {
        usleep(20_000)
    }
}

private enum Selection {
    case text(String)
    case none
    /// The app does not tell, or cannot be relied on.
    case unknown
}

private func selection() -> Selection {
    guard let focused = focusedElement() else { return .unknown }
    if let text = value(kAXSelectedTextAttribute, of: focused) as? String, !text.isEmpty { return .text(text) }
    // Editors on web pages, such as Google Docs, keep their selection to themselves.
    if value("ChromeAXNodeId", of: focused) != nil { return .unknown }
    guard let range = value(kAXSelectedTextRangeAttribute, of: focused), CFGetTypeID(range) == AXValueGetTypeID()
    else { return .unknown }
    var selected = CFRange()
    guard AXValueGetValue(range as! AXValue, .cfRange, &selected) else { return .unknown }
    return selected.length == 0 ? .none : .unknown
}

/// The text that an app has put on the clipboard for a selection. Without one, many editors copy the
/// whole line instead.
func copiedSelection(from pasteboard: NSPasteboard) -> String? {
    let types = pasteboard.types ?? []
    guard !types.contains(.fileURL), let text = pasteboard.string(forType: .string), !text.isEmpty else { return nil }
    // Visual Studio Code and other editors made with Monaco say which it is.
    let marks: [(String, String.Encoding)] = [
        ("vscode-editor-data", .utf8), ("org.chromium.web-custom-data", .utf16LittleEndian),
    ]
    for (type, encoding) in marks {
        guard let data = pasteboard.data(forType: .init(type)) else { continue }
        func says(_ value: String) -> Bool {
            data.range(of: "\"isFromEmptySelection\":\(value)".data(using: encoding)!) != nil
        }
        if says("true") { return nil }
        if says("false") { return text }
    }
    return text.last?.isNewline == true && !text.dropLast().contains(where: \.isNewline) ? nil : text
}

/// Has the app copy its selection, then puts the clipboard back as it was.
private func copySelection() -> String? {
    waitForKeys()
    let pasteboard = NSPasteboard.general
    let before = DispatchQueue.main.sync {
        contents(of: pasteboard).map { ($0, pasteboard.changeCount, key(typing: "c", usually: kVK_ANSI_C)) }
    }
    guard let (saved, change, key) = before else { return nil }
    press(key)
    var copied: String?
    for _ in 0..<25 {
        usleep(20_000)
        guard pasteboard.changeCount != change else { continue }
        // The app may still be adding the other formats.
        usleep(50_000)
        copied = DispatchQueue.main.sync { copiedSelection(from: pasteboard) }
        DispatchQueue.main.sync {
            pasteboard.clearContents()
            if !saved.isEmpty { pasteboard.writeObjects(saved) }
        }
        break
    }
    return copied
}

/// The text that is selected in the given app, or null. With `copy`, uses the clipboard if the app does
/// not tell; that blocks and needs the main thread, so call it on another one. Free the result.
@_cdecl("text_input_selection")
public func textInputSelection(_ app: Int32, _ copy: Bool) -> UnsafeMutablePointer<CChar>? {
    guard textInputAllowed(false), !textInputSecret(), textInputApp() == app else { return nil }
    switch selection() {
    case .text(let text): return strdup(text)
    case .none: return nil
    case .unknown: return copy ? copySelection().flatMap { strdup($0) } : nil
    }
}

@_cdecl("text_input_free")
public func textInputFree(_ text: UnsafeMutablePointer<CChar>?) { free(text) }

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
    waitForKeys()
    if textInputSecret() { return .secret }
    guard DispatchQueue.main.sync(execute: textInputApp) == app else { return .otherApp }

    let pasteboard = NSPasteboard.general
    var saved: [NSPasteboardItem] = []
    var change = 0
    var pasteKey = CGKeyCode()
    let readable = DispatchQueue.main.sync {
        guard let copies = contents(of: pasteboard) else { return false }
        saved = copies
        pasteKey = key(typing: "v", usually: kVK_ANSI_V)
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

    press(pasteKey)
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
