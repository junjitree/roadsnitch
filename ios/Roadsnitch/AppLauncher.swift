import Foundation

/// Experiment: iOS's private `LSApplicationWorkspace`, which opens an app by
/// its bundle ID. Private API, fine for a sideloaded build only. Whether iOS
/// honours it from the background or a locked phone is what the log is for.
enum AppLauncher {
    /// `-[LSApplicationWorkspace openApplicationWithBundleID:]`, returning
    /// BOOL; there is no header to check it against.
    private typealias Open = @convention(c) (AnyObject, Selector, NSString) -> Bool

    /// Nil if the class or method is missing; otherwise iOS's answer.
    static func open(_ bundleID: String) -> Bool? {
        let shared = NSSelectorFromString("defaultWorkspace")
        let open = NSSelectorFromString("openApplicationWithBundleID:")
        guard let type = NSClassFromString("LSApplicationWorkspace") as? NSObject.Type,
              type.responds(to: shared),
              let workspace = type.perform(shared)?.takeUnretainedValue() as? NSObject,
              workspace.responds(to: open)
        else { return nil }
        let call = unsafeBitCast(workspace.method(for: open), to: Open.self)
        return call(workspace, open, bundleID as NSString)
    }
}
