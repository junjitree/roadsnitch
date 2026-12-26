import Foundation

/// A made-up route that plays itself through, counting down to each
/// manoeuvre: for trying the navigation screens on the simulator or the bike
/// before there is a real navigation source.
@MainActor
final class DemoRoute: ObservableObject {
    struct Step {
        let maneuver: RsManeuver
        let side: RsSide
        /// Roundabout exit, or 0.
        let exit: UInt8
        let road: String
        /// Distance at which the step comes up.
        let metres: UInt32
    }

    /// One of each kind of screen: a plain turn, a numbered roundabout exit,
    /// a slight turn, kilometres, and arriving.
    static let steps = [
        Step(maneuver: RS_MANEUVER_DEPART, side: RS_SIDE_NONE, exit: 0, road: "Demo Avenue", metres: 150),
        Step(maneuver: RS_MANEUVER_TURN, side: RS_SIDE_LEFT, exit: 0, road: "First Street", metres: 400),
        Step(maneuver: RS_MANEUVER_ROUNDABOUT, side: RS_SIDE_RIGHT, exit: 2, road: "Ring Road", metres: 600),
        Step(maneuver: RS_MANEUVER_SLIGHT_TURN, side: RS_SIDE_RIGHT, exit: 0, road: "Harbour Road", metres: 1_500),
        Step(maneuver: RS_MANEUVER_ARRIVE, side: RS_SIDE_RIGHT, exit: 0, road: "", metres: 300),
    ]
    /// How far the made-up rider gets each tick.
    private static let metresPerTick: UInt32 = 50
    private static let tick: Duration = .seconds(1)
    /// How long "arrived" stays up before the route ends.
    private static let holdAtEnd: Duration = .seconds(5)

    @Published private(set) var running = false
    /// A step and the metres left to it.
    var onStep: ((Step, UInt32) -> Void)?
    /// The route stopped or finished.
    var onEnd: (() -> Void)?
    private var task: Task<Void, Never>?

    func start() {
        stop()
        running = true
        task = Task { [weak self] in await self?.play() }
    }

    func stop() {
        task?.cancel()
        task = nil
        guard running else { return }
        running = false
        onEnd?()
    }

    private func play() async {
        for step in Self.steps {
            var left = step.metres
            while true {
                onStep?(step, left)
                if left == 0 { break }
                try? await Task.sleep(for: Self.tick)
                if Task.isCancelled { return }
                left -= min(left, Self.metresPerTick)
            }
        }
        try? await Task.sleep(for: Self.holdAtEnd)
        if Task.isCancelled { return }
        task = nil
        running = false
        onEnd?()
    }
}
