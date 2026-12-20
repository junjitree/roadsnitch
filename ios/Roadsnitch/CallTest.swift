import CallKit

/// A test, not a feature (2026-12-20): whether CallKit's own request API
/// will answer or end a call that belongs to another app. `CXCallObserver`
/// gives every call's identifier, and `CXCallController` takes an answer or
/// end action for an identifier; it is documented for an app's own calls, so
/// a refusal is the expected result, and the log records iOS's reason. While
/// a call rings or is connected, `AppModel` sends two presses here.
@MainActor
final class CallTest: NSObject, CXCallObserverDelegate {
    enum Ask: String {
        case answer, end
    }

    /// After a press, how long until the calls are logged again.
    private static let lookAgain: TimeInterval = 2

    private let observer = CXCallObserver()
    private let controller = CXCallController()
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

    /// Asks CallKit to answer or end the first call that has not ended, and
    /// logs its reply and the calls before and after.
    func press(_ ask: Ask) {
        guard let call = observer.calls.first(where: { !$0.hasEnded }) else { return }
        log.add("call test: \(ask.rawValue); calls: \(calls)")
        let action: CXAction = ask == .answer ? CXAnswerCallAction(call: call.uuid) : CXEndCallAction(call: call.uuid)
        controller.request(CXTransaction(action: action)) { [weak self] error in
            let reply = error.map { "refused: \($0 as NSError)" } ?? "accepted"
            Task { @MainActor in self?.log.add("call test: \(ask.rawValue) \(reply)") }
        }
        Task {
            try? await Task.sleep(nanoseconds: UInt64(Self.lookAgain * 1_000_000_000))
            log.add("call test: \(Int(Self.lookAgain)) s after \(ask.rawValue); calls: \(calls)")
        }
    }

    nonisolated func callObserver(_: CXCallObserver, callChanged _: CXCall) {
        MainActor.assumeIsolated { log.add("call test: calls changed: \(calls)") }
    }
}
