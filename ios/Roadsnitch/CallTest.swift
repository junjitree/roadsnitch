import CallKit

/// A test, not a feature (2026-12-20): whether this app can answer or end a
/// phone call for the rider. iOS gives apps no way to; it only lets them
/// watch calls (`CXCallObserver`). MediaRemote's play, pause and toggle went
/// to the music app and left a ringing call ringing. This tries the private
/// TelephonyUtilities framework, which the Phone app uses: while a call
/// rings or is connected, `AppModel` sends two of the dash's presses here,
/// and the log says how far each got and what it did to the call.
@MainActor
final class CallTest: NSObject, CXCallObserverDelegate {
    enum Ask: String {
        case answer, end
    }

    /// After a press, how long until the calls are logged again.
    private static let lookAgain: TimeInterval = 2
    private static let framework = "/System/Library/PrivateFrameworks/TelephonyUtilities.framework/TelephonyUtilities"

    private let observer = CXCallObserver()
    private let log: EventLog

    init(log: EventLog) {
        self.log = log
        super.init()
        observer.setDelegate(self, queue: .main)
    }

    /// A call is ringing or connected.
    var inCall: Bool { observer.calls.contains { !$0.hasEnded } }

    private var calls: String {
        let all = observer.calls.map { call in
            let state = call.hasEnded ? "ended" : call.hasConnected ? "connected" : "ringing"
            return "\(call.isOutgoing ? "outgoing" : "incoming") \(state)"
        }
        return all.isEmpty ? "none" : all.joined(separator: ", ")
    }

    /// Asks iOS's call centre to answer the ringing call or end the current
    /// one, and logs the calls before and after. Off the main thread: an app
    /// without the Phone app's entitlement may get no answer at all.
    func press(_ ask: Ask) {
        log.add("call test: \(ask.rawValue); calls: \(calls)")
        DispatchQueue.global().async { [log] in
            let steps = Self.perform(ask)
            DispatchQueue.main.async { log.add("call test: \(ask.rawValue): \(steps)") }
        }
        Task {
            try? await Task.sleep(nanoseconds: UInt64(Self.lookAgain * 1_000_000_000))
            log.add("call test: \(Int(Self.lookAgain)) s after \(ask.rawValue); calls: \(calls)")
        }
    }

    /// Each step checks that the object answers the selector before sending
    /// it: there is no header, and a missing one would end the app.
    private nonisolated static func perform(_ ask: Ask) -> String {
        guard dlopen(framework, RTLD_NOW) != nil else { return "no TelephonyUtilities" }
        guard let type = NSClassFromString("TUCallCenter") as? NSObject.Type else { return "no TUCallCenter" }
        let shared = NSSelectorFromString("sharedInstance")
        guard type.responds(to: shared),
              let center = type.perform(shared)?.takeUnretainedValue() as? NSObject
        else { return "no shared call centre" }
        let (find, act) = ask == .answer
            ? ("incomingCall", "answerCall:")
            : ("frontmostCall", "disconnectCall:")
        let finder = NSSelectorFromString(find)
        guard center.responds(to: finder) else { return "call centre has no \(find)" }
        guard let call = center.perform(finder)?.takeUnretainedValue() else { return "\(find) gave no call" }
        let action = NSSelectorFromString(act)
        guard center.responds(to: action) else { return "call centre has no \(act)" }
        _ = center.perform(action, with: call)
        return "sent \(act) for \(type(of: call))"
    }

    nonisolated func callObserver(_: CXCallObserver, callChanged _: CXCall) {
        MainActor.assumeIsolated { log.add("call test: calls changed: \(calls)") }
    }
}
