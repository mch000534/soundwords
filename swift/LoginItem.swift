import AppKit
import ServiceManagement

/// Known to `login.rs`.
private enum State: Int32 {
    case off = 0
    case on = 1
    /// The user has turned it off in System Settings, and only they can turn it on again, there.
    case refused = 2
}

private func current() -> State {
    switch SMAppService.mainApp.status {
    case .enabled: .on
    case .requiresApproval: .refused
    default: .off
    }
}

@_cdecl("login_item")
public func loginItem() -> Int32 { current().rawValue }

/// Returns the state it is in afterwards. On failure, `reason` is why, for the caller to free.
@_cdecl("set_login_item")
public func setLoginItem(_ on: Bool, _ reason: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>) -> Int32 {
    do {
        if on {
            try SMAppService.mainApp.register()
        } else {
            try SMAppService.mainApp.unregister()
        }
    } catch {
        // Registering also fails when the user has to allow it, which the state tells.
        if current() != .refused { reason.pointee = strdup(error.localizedDescription) }
    }
    return current().rawValue
}

@_cdecl("open_login_items")
public func openLoginItems() { SMAppService.openSystemSettingsLoginItems() }

/// Whether macOS has opened the app because the user logged in. Only known while the app starts.
@_cdecl("opened_at_login")
public func openedAtLogin() -> Bool {
    let event = NSAppleEventManager.shared().currentAppleEvent
    return event?.eventID == AEEventID(kAEOpenApplication)
        && event?.paramDescriptor(forKeyword: AEKeyword(keyAEPropData))?.enumCodeValue
            == OSType(keyAELaunchedAsLogInItem)
}
