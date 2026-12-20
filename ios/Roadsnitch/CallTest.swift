import CallKit

/// A test, not a feature (2026-12-20): whether a button press sent through
/// iOS answers or ends a phone call, as a headset's button does. iOS gives
/// apps no way to answer or decline a call; it only lets them watch calls
/// (`CXCallObserver`). While a call rings or is connected, `AppModel` sends
/// the dash's presses here, and the log says what each did to the call.
@MainActor
final class CallTest: NSObject, CXCallObserverDelegate {
    /// After a press, how long until the calls are logged again.
    private static let lookAgain: TimeInterval = 2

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

    /// Sends the command through iOS and logs the calls before and after.
    func press(_ command: MediaRemote.Command) {
        let sent = MediaRemote.send(command)
        log.add("call test: sent \(command) (\(sent.map(String.init) ?? "no MediaRemote")); calls: \(calls)")
        Task {
            try? await Task.sleep(nanoseconds: UInt64(Self.lookAgain * 1_000_000_000))
            log.add("call test: \(Int(Self.lookAgain)) s after \(command); calls: \(calls)")
        }
    }

    nonisolated func callObserver(_: CXCallObserver, callChanged _: CXCall) {
        MainActor.assumeIsolated { log.add("call test: calls changed: \(calls)") }
    }
}
