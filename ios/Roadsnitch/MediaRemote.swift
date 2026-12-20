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

    private static let handle = dlopen(path, RTLD_NOW)

    /// The symbol's C signature is the typealias above; there is no header
    /// to check it against, so the phone's log is the check.
    private static func symbol<T>(_ name: String, as type: T.Type) -> T? {
        guard let handle, let symbol = dlsym(handle, name) else { return nil }
        return unsafeBitCast(symbol, to: type)
    }

    /// `Boolean MRMediaRemoteSendCommandToApp(MRMediaRemoteCommand,
    /// CFDictionaryRef, MROriginRef, CFStringRef, MRSendCommandAppOptions,
    /// dispatch_queue_t, void (^)(MRSendCommandError, CFArrayRef))`, as
    /// WebKit's MediaRemoteSPI.h declares it.
    private typealias SendCommandToApp = @convention(c) (
        UInt32, CFDictionary?, OpaquePointer?, CFString, UInt32, DispatchQueue,
        @convention(block) (UInt32, CFArray?) -> Void
    ) -> UInt8
    /// `MROriginRef MRMediaRemoteGetLocalOrigin(void)`.
    private typealias GetLocalOrigin = @convention(c) () -> OpaquePointer?

    private static let sendCommand = symbol("MRMediaRemoteSendCommand", as: SendCommand.self)
    private static let sendCommandToApp = symbol("MRMediaRemoteSendCommandToApp", as: SendCommandToApp.self)
    private static let localOrigin = symbol("MRMediaRemoteGetLocalOrigin", as: GetLocalOrigin.self)

    /// Sends a command to the now-playing app. Nil if the framework or the
    /// function is missing; otherwise MediaRemote's own answer, which may be
    /// true even when iOS drops the command.
    static func send(_ command: Command) -> Bool? {
        sendCommand.map { $0(command.rawValue, nil) != 0 }
    }

    /// Experiment: sends a command to the app named by `bundleID` rather
    /// than to the now-playing one. `options` is MediaRemote's undocumented
    /// `MRSendCommandAppOptions`. `done` gets MediaRemote's error code (0 is
    /// none) and the handlers' statuses, on the main queue. Nil if the
    /// functions are missing; otherwise MediaRemote's immediate answer.
    static func send(
        _ command: Command, to bundleID: String, options: UInt32,
        done: @escaping @MainActor (UInt32, String) -> Void
    ) -> Bool? {
        guard let sendCommandToApp else { return nil }
        let origin = localOrigin?()
        return sendCommandToApp(
            command.rawValue, nil, origin, bundleID as CFString, options, .main
        ) { error, statuses in
            MainActor.assumeIsolated {
                done(error, statuses.map { String(describing: $0) } ?? "none")
            }
        } != 0
    }

}
