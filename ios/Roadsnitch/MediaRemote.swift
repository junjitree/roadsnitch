import Foundation

/// iOS's private MediaRemote framework, through which the lock screen and
/// Control Center send play and pause to whichever app played last. iOS
/// wakes or relaunches a music app for such a command, which nothing public
/// lets a third-party app do. Private API: fine for a sideloaded build,
/// rejected on the App Store. Sending works from this app (verified with
/// Spotify suspended and closed); MediaRemote's questions do not: it
/// answered "not playing" while Spotify played, and "no now-playing app"
/// right after Spotify paused.
enum MediaRemote {
    /// Values of MediaRemote's `MRMediaRemoteCommand`.
    enum Command: UInt32 {
        case play = 0
        case togglePlayPause = 2
        case nextTrack = 4
        case previousTrack = 5
    }

    /// `Boolean MRMediaRemoteSendCommand(MRMediaRemoteCommand, NSDictionary *)`.
    private typealias SendCommand = @convention(c) (UInt32, CFDictionary?) -> UInt8

    private static let path = "/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote"

    /// `void MRMediaRemoteSetNowPlayingApplicationOverrideEnabled(Boolean)`.
    private typealias SetOverrideEnabled = @convention(c) (DarwinBoolean) -> Void
    /// `void MRMediaRemoteSetOverriddenNowPlayingApplication(NSString *)`;
    /// nil clears it.
    private typealias SetOverriddenApplication = @convention(c) (CFString?) -> Void

    private static let handle = dlopen(path, RTLD_NOW)

    /// The C signatures are the typealiases above, taken from macOS's
    /// MediaRemote as reverse-engineered by others; there is no header to
    /// check them against, so the phone's log is the check.
    private static func symbol<T>(_ name: String, as type: T.Type) -> T? {
        guard let handle, let symbol = dlsym(handle, name) else { return nil }
        return unsafeBitCast(symbol, to: type)
    }

    private static let sendCommand = symbol("MRMediaRemoteSendCommand", as: SendCommand.self)
    private static let setOverrideEnabled =
        symbol("MRMediaRemoteSetNowPlayingApplicationOverrideEnabled", as: SetOverrideEnabled.self)
    private static let setOverriddenApplication =
        symbol("MRMediaRemoteSetOverriddenNowPlayingApplication", as: SetOverriddenApplication.self)

    /// Sends a command to the now-playing app. Nil if the framework or the
    /// function is missing; otherwise MediaRemote's own answer, which may be
    /// true even when iOS drops the command.
    static func send(_ command: Command) -> Bool? {
        sendCommand.map { $0(command.rawValue, nil) != 0 }
    }

    /// Experiment: make iOS treat this app as the now-playing one, so a
    /// command reaches it even when iOS has lost track of it; nil clears
    /// it. The override is system-wide and stays until cleared, so every
    /// other media control follows it meanwhile. False if either function
    /// is missing.
    @discardableResult
    static func overrideNowPlaying(_ bundleID: String?) -> Bool {
        guard let setOverrideEnabled, let setOverriddenApplication else { return false }
        if let bundleID {
            // Enabled first: setting the application while the override is
            // disabled did not take on macOS (mediaremote-adapter).
            setOverrideEnabled(true)
            setOverriddenApplication(bundleID as CFString)
        } else {
            setOverriddenApplication(nil)
            setOverrideEnabled(false)
        }
        return true
    }
}
