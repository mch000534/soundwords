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

/// When this app last pressed a key itself, in seconds since the Mac started.
private(set) var lastPress: TimeInterval = 0

/// Presses a key. Others that the user holds down would turn that into another shortcut, so call
/// `waitForKeys` first.
private func press(_ key: CGKeyCode, with flags: CGEventFlags = .maskCommand) {
    DispatchQueue.main.async { lastPress = ProcessInfo.processInfo.systemUptime }
    let source = CGEventSource(stateID: .privateState)
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: down)
        event?.flags = flags
        event?.post(tap: .cghidEventTap)
    }
}

private func waitForKeys() {
    let held: CGEventFlags = [.maskCommand, .maskControl, .maskAlternate, .maskShift]
    for _ in 0..<100 where !CGEventSource.flagsState(.combinedSessionState).isDisjoint(with: held) {
        usleep(20_000)
    }
}

private func parameterized(_ attribute: String, _ parameter: CFTypeRef, of element: AXUIElement) -> CFTypeRef? {
    var value: CFTypeRef?
    let result = AXUIElementCopyParameterizedAttributeValue(element, attribute as CFString, parameter, &value)
    return result == .success ? value : nil
}

private func selectedRange(of element: AXUIElement) -> CFRange? {
    guard let value = value(kAXSelectedTextRangeAttribute, of: element), CFGetTypeID(value) == AXValueGetTypeID()
    else { return nil }
    var range = CFRange()
    return AXValueGetValue(value as! AXValue, .cfRange, &range) ? range : nil
}

/// Where the text cursor is on screen, measured from the top left of the first one.
func textCursor() -> CGRect? {
    guard let focused = focusedElement() else { return nil }
    func bounds(_ attribute: String, _ parameter: CFTypeRef) -> CGRect? {
        guard let value = parameterized(attribute, parameter, of: focused), CFGetTypeID(value) == AXValueGetTypeID()
        else { return nil }
        var rect = CGRect()
        // Apps that do not know answer with an empty rectangle, or one around everything.
        guard AXValueGetValue(value as! AXValue, .cgRect, &rect), rect.height > 4, rect.height < 200 else { return nil }
        return rect
    }
    if var range = selectedRange(of: focused) {
        func find(_ range: CFRange) -> CGRect? {
            var range = range
            return AXValueCreate(.cfRange, &range).flatMap { bounds(kAXBoundsForRangeParameterizedAttribute, $0) }
        }
        range = CFRange(location: range.location + range.length, length: 0)
        if let rect = find(range) { return rect }
        if range.location > 0, let rect = find(CFRange(location: range.location - 1, length: 1)) {
            return CGRect(x: rect.maxX, y: rect.minY, width: 0, height: rect.height)
        }
    }
    // Web pages have their own way.
    return value("AXSelectedTextMarkerRange", of: focused).flatMap { bounds("AXBoundsForTextMarkerRange", $0) }
}

/// Finds a text right before the cursor. Only succeeds in apps that also let it be selected.
private func find(_ text: String) -> (AXUIElement, cursor: CFRange, found: CFRange)? {
    guard let focused = focusedElement(), let cursor = selectedRange(of: focused), cursor.length == 0 else { return nil }
    let length = text.utf16.count
    var settable = DarwinBoolean(false)
    AXUIElementIsAttributeSettable(focused, kAXSelectedTextRangeAttribute as CFString, &settable)
    var range = CFRange(location: cursor.location - length, length: length)
    guard settable.boolValue, length > 0, range.location >= 0, let parameter = AXValueCreate(.cfRange, &range),
        parameterized(kAXStringForRangeParameterizedAttribute, parameter, of: focused) as? String == text
    else { return nil }
    return (focused, cursor, range)
}

/// Whether the text is right before the cursor of the given app, and can be replaced there.
@_cdecl("text_input_precedes")
public func textInputPrecedes(_ text: UnsafePointer<CChar>, _ app: Int32) -> Bool {
    textInputAllowed(false) && textInputApp() == app && find(String(cString: text)) != nil
}

private func select(_ range: CFRange, in element: AXUIElement) {
    var range = range
    guard let value = AXValueCreate(.cfRange, &range) else { return }
    AXUIElementSetAttributeValue(element, kAXSelectedTextRangeAttribute as CFString, value)
    // Some apps answer before they have done it.
    usleep(50_000)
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
    return selectedRange(of: focused)?.length == 0 ? .none : .unknown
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
    /// The text to replace is not there any more.
    case changed = 6
}

/// Pastes text at the cursor of the given app, then puts the clipboard back as it was.
/// With `old`, replaces that text, which has to be right before the cursor.
/// Blocks for up to a few seconds and needs the main thread meanwhile, so call it on another one.
@_cdecl("text_input_paste")
public func textInputPaste(_ text: UnsafePointer<CChar>, _ app: Int32, _ old: UnsafePointer<CChar>?) -> Int32 {
    let offer = Offer(String(cString: text))
    guard let old = old.map({ String(cString: $0) }) else { return paste(offer, app).rawValue }
    guard textInputAllowed(false) else { return Outcome.notAllowed.rawValue }
    waitForKeys()
    guard textInputApp() == app else { return Outcome.otherApp.rawValue }
    guard let (element, cursor, found) = find(old) else { return Outcome.changed.rawValue }
    select(found, in: element)
    guard value(kAXSelectedTextAttribute, of: element) as? String == old else {
        select(cursor, in: element)
        return Outcome.changed.rawValue
    }
    if offer.text.isEmpty {
        press(CGKeyCode(kVK_Delete), with: [])
        return Outcome.done.rawValue
    }
    let outcome = paste(offer, app)
    if outcome != .done { select(cursor, in: element) }
    return outcome.rawValue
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
