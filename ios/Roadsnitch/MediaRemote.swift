import Foundation

/// iOS's private MediaRemote framework, through which the lock screen and
/// Control Center send play and pause to whichever app played last. iOS
/// wakes or relaunches a music app for such a command, which nothing public
/// lets a third-party app do. Private API: fine for a sideloaded build,
/// rejected on the App Store. Sending works from this app (verified with
/// Spotify suspended and closed), but for a closed Spotify iOS gives the
/// command to Apple Music when that app is installed. MediaRemote's
/// questions do not work: it answered "not playing" while Spotify played,
/// and "no now-playing app" right after Spotify paused.
enum MediaRemote {
    /// Values of MediaRemote's `MRMediaRemoteCommand`.
    enum Command: UInt32 {
        /// Only `CallTest` sends these two.
        case play = 0
        case pause = 1
        case togglePlayPause = 2
        case nextTrack = 4
        case previousTrack = 5
    }

    /// `Boolean MRMediaRemoteSendCommand(MRMediaRemoteCommand, NSDictionary *)`.
    private typealias SendCommand = @convention(c) (UInt32, CFDictionary?) -> UInt8

    private static let path = "/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote"

    private static let sendCommand: SendCommand? = {
        guard let handle = dlopen(path, RTLD_NOW), let symbol = dlsym(handle, "MRMediaRemoteSendCommand") else {
            return nil
        }
        // The symbol's C signature is the typealias above; there is no
        // header to check it against, so the phone's log is the check.
        return unsafeBitCast(symbol, to: SendCommand.self)
    }()

    /// Sends a command to the now-playing app. Nil if the framework or the
    /// function is missing; otherwise MediaRemote's own answer, which may be
    /// true even when iOS drops the command.
    static func send(_ command: Command) -> Bool? {
        sendCommand.map { $0(command.rawValue, nil) != 0 }
    }
}
