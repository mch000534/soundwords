import AppKit

/// Makes this the app that gets the keys. macOS can ignore an app that asks so itself while the user is in
/// another one, as after a global shortcut, but not Launch Services.
@_cdecl("come_forward")
public func comeForward() {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) {
        guard !NSApp.isActive, Bundle.main.bundleIdentifier != nil else { return }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: configuration)
    }
}
