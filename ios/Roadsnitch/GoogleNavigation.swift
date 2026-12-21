import CoreLocation
import Foundation
import GoogleMaps
import GoogleNavigation

/// Turn-by-turn guidance from Google's Navigation SDK, without a map on
/// screen: each update of the next manoeuvre goes to `onStep`, as the demo
/// route's do. Runs on the rider's own API key, kept in the Keychain.
///
/// Google's terms forbid using the SDK with a device embedded in a vehicle
/// (Maps Platform Terms 3.2.3(f)); the README says so. What they do allow
/// is followed: no step, road name or time is stored or logged, only
/// manoeuvre codes and distances.
@MainActor
final class GoogleNavigation: NSObject, ObservableObject {
    /// A destination: a name for the screen and where it is.
    struct Place: Codable, Hashable, Identifiable {
        let name: String
        let latitude: Double
        let longitude: Double
        var id: String { "\(name) \(latitude) \(longitude)" }
        var coordinate: CLLocationCoordinate2D { .init(latitude: latitude, longitude: longitude) }
    }

    /// Google bills each destination set; 1,000 a month are free. The
    /// default limit spread over a 31-day month stays inside that.
    static let defaultDailyLimit = 30
    /// What the daily limit can be set to.
    static let dailyLimitRange = 1...200
    /// Places kept in Recent.
    private static let recentCount = 10
    /// How long "arrived" stays up before the route ends.
    private static let holdAtArrival: Duration = .seconds(5)
    /// `GMSRouteStatus.locationUnavailable`, as the error's code.
    private static let locationUnavailable = 9
    /// How often and how long to wait for a first position.
    private static let locationRetries = 5
    private static let locationWait: Duration = .seconds(2)
    private static let keyService = "roadsnitch.google-api-key"
    private static let keyAccount = "default"

    @Published private(set) var hasKey = false
    /// The key given to the SDK in this run; the SDK takes one per launch.
    private var providedKey: String?
    @Published private(set) var status = ""
    /// A route is being looked for: `status` says so, and is no problem.
    @Published private(set) var finding = false
    /// The place routed to, if any: previewed first, then guided to.
    @Published private(set) var destination: Place?
    /// Guidance is running, as opposed to a route only being previewed.
    @Published private(set) var guiding = false
    /// What is left of the route, for the screen: previewed, then live.
    struct Remaining: Equatable {
        let seconds: TimeInterval
        let metres: CLLocationDistance

        /// "25 min".
        var time: String {
            Duration.seconds(seconds).formatted(.units(allowed: [.hours, .minutes], width: .abbreviated))
        }

        /// "11 km · 11:24 PM": the distance and the arrival time.
        var detail: String {
            Measurement(value: metres, unit: UnitLength.meters).formatted(
                .measurement(width: .abbreviated, usage: .road))
                + " · " + Date.now.addingTimeInterval(seconds).formatted(date: .omitted, time: .shortened)
        }
    }

    @Published private(set) var remaining: Remaining?
    /// Voice guidance is off; the dash and the map still guide.
    @Published var muted = UserDefaults.standard.bool(forKey: "nav-muted") {
        didSet {
            UserDefaults.standard.set(muted, forKey: "nav-muted")
            applyVoice()
        }
    }
    @Published private(set) var recents: [Place]

    /// A place kept under a button of its own on the map.
    enum Shortcut: String, CaseIterable, Identifiable {
        case home, work

        var id: String { rawValue }
        var title: String { self == .home ? "Home" : "Work" }
        var icon: String { self == .home ? "house.fill" : "briefcase.fill" }
    }

    /// The saved shortcuts, by `Shortcut.rawValue`. Kept on the phone only.
    @Published private(set) var shortcuts: [String: Place]
    @Published var motorcycleRoutes = UserDefaults.standard.bool(forKey: "nav-two-wheeler") {
        didSet { UserDefaults.standard.set(motorcycleRoutes, forKey: "nav-two-wheeler") }
    }
    @Published var dailyLimit =
        UserDefaults.standard.object(forKey: "nav-daily-limit") as? Int ?? GoogleNavigation.defaultDailyLimit
    {
        didSet { UserDefaults.standard.set(dailyLimit, forKey: "nav-daily-limit") }
    }
    /// For testing at a desk: Google's simulator drives the route, since
    /// guidance only moves on when the phone does.
    @Published var simulateDrive = UserDefaults.standard.bool(forKey: "nav-simulate") {
        didSet { UserDefaults.standard.set(simulateDrive, forKey: "nav-simulate") }
    }
    /// For screenshots: the app acts as if the phone were at `standIn`, so
    /// no picture of it shows where the rider is. Recent places are
    /// neither shown nor added to meanwhile.
    @Published var elsewhere = UserDefaults.standard.bool(forKey: "nav-elsewhere") {
        didSet { UserDefaults.standard.set(elsewhere, forKey: "nav-elsewhere") }
    }
    /// Tokyo Station.
    private static let standIn = CLLocationCoordinate2D(latitude: 35.681236, longitude: 139.767125)
    /// How many times real speed the simulated drive runs.
    private static let simulatedSpeed: Float = 3
    /// Destinations set today, as counted against `dailyLimit`.
    @Published private(set) var usedToday = 0

    /// The next manoeuvre and the metres to it.
    var onStep: ((RsManeuver, RsSide, UInt8, UInt32, String) -> Void)?
    /// Guidance stopped or arrived.
    var onEnd: (() -> Void)?

    private let log: EventLog
    private let location = CLLocationManager()
    private var session: GMSNavigationSession?
    private var arrivalTask: Task<Void, Never>?

    init(log: EventLog) {
        self.log = log
        recents = (UserDefaults.standard.data(forKey: "nav-recents"))
            .flatMap { try? JSONDecoder().decode([Place].self, from: $0) } ?? []
        shortcuts = (UserDefaults.standard.data(forKey: "nav-shortcuts"))
            .flatMap { try? JSONDecoder().decode([String: Place].self, from: $0) } ?? [:]
        super.init()
        usedToday = todaysCount()
        if let key = Self.loadKey() {
            hasKey = true
            provide(key)
        }
    }

    // MARK: The key

    private static func loadKey() -> String? {
        Keychain.load(service: keyService, account: keyAccount).flatMap { String(data: $0, encoding: .utf8) }
    }

    func saveKey(_ key: String) {
        let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty else { return }
        let saved = Keychain.save(Data(key.utf8), service: Self.keyService, account: Self.keyAccount)
        guard saved == errSecSuccess else {
            status = "Could not save the key (Keychain status \(saved))"
            return
        }
        hasKey = true
        provide(key)
    }

    func forgetKey() {
        stop()
        Keychain.delete(service: Self.keyService, account: Self.keyAccount)
        hasKey = false
        status = providedKey == nil ? "" : "Key removed; the old one stays in use until the app restarts"
    }

    private func provide(_ key: String) {
        if let providedKey {
            if providedKey != key { status = "New key saved; restart the app to use it" }
            return
        }
        GMSServices.provideAPIKey(key)
        providedKey = key
        log.add("navigation: Google key given to the SDK \(GMSNavigationServices.navSDKVersion())")
    }

    // MARK: Guidance

    /// Ask for location while the app is on screen; guidance keeps it with
    /// the phone locked.
    func requestLocation() {
        if location.authorizationStatus == .notDetermined {
            location.requestWhenInUseAuthorization()
        }
        // So a position is known by the time a route or a search wants one.
        location.startUpdatingLocation()
    }

    /// The app left the screen: without a route, nothing needs the position.
    func restLocation() {
        guard destination == nil else { return }
        location.stopUpdatingLocation()
        session?.roadSnappedLocationProvider?.stopUpdatingLocation()
    }

    /// Route to a place and start guidance, once Google's terms dialog has
    /// been accepted and today's limit allows another destination.
    func start(to place: Place) {
        guard providedKey != nil, hasKey else {
            status = "Add a Google API key first"
            return
        }
        requestLocation()
        let options = GMSNavigationTermsAndConditionsOptions(companyName: "RoadSnitch")
        GMSNavigationServices.showTermsAndConditionsDialogIfNeeded(with: options) { [weak self] accepted in
            Task { @MainActor in
                guard let self else { return }
                guard accepted else {
                    self.status = "Google's terms must be accepted to navigate"
                    return
                }
                self.route(to: place)
            }
        }
    }

    private func route(to place: Place) {
        usedToday = todaysCount()
        guard usedToday < dailyLimit else {
            status = "Today's limit of \(dailyLimit) destinations is used up"
            log.add("navigation: daily limit reached (\(dailyLimit))")
            return
        }
        guard let session = session ?? GMSNavigationServices.createNavigationSession(),
            let navigator = session.navigator
        else {
            status = "Google's navigation did not start (terms not accepted?)"
            return
        }
        if self.session == nil {
            self.session = session
            navigator.add(self)
        }
        guard GMSNavigationWaypoint(location: place.coordinate, title: place.name) != nil else {
            status = "That place cannot be routed to"
            return
        }
        arrivalTask?.cancel()
        session.travelMode = motorcycleRoutes ? .twoWheeler : .driving
        session.isStarted = true
        count()
        status = "Finding a route…"
        finding = true
        log.add("navigation: routing (\(motorcycleRoutes ? "two-wheeler" : "driving")), destination \(usedToday) today")
        // Google needs the rider's position to route from. Its provider
        // was only started with guidance, and a route asked for soon after
        // launch failed with "location unavailable" (2026-12-20).
        session.roadSnappedLocationProvider?.startUpdatingLocation()
        if elsewhere {
            session.locationSimulator?.simulateLocation(at: Self.standIn)
            log.add("navigation: routing from the stand-in position")
        }
        request(place, retries: Self.locationRetries)
        remember(place)
    }

    /// Asks Google for the route, again after a pause while it has no
    /// position yet.
    private func request(_ place: Place, retries: Int) {
        guard let waypoint = GMSNavigationWaypoint(location: place.coordinate, title: place.name) else { return }
        session?.navigator?.setDestinations([waypoint]) { [weak self] _, error in
            let code = (error as NSError?)?.code
            let error = error.map { "\($0.localizedDescription) (\(($0 as NSError).code))" }
            Task { @MainActor in
                guard let self else { return }
                guard let error else {
                    self.preview(place)
                    return
                }
                self.log.add("navigation: no route: \(error)")
                guard code == Self.locationUnavailable, retries > 0 else {
                    self.status = "No route: \(error)"
                    self.finding = false
                    return
                }
                self.status = "Waiting for your position…"
                try? await Task.sleep(for: Self.locationWait)
                self.request(place, retries: retries - 1)
            }
        }
    }

    /// The route is found: show it and wait for the rider to start.
    private func preview(_ place: Place) {
        destination = place
        guiding = false
        // The screen shows the route; only waits and problems are said.
        status = ""
        finding = false
        log.add("navigation: route ready")
        guard let navigator = session?.navigator else { return }
        let time = navigator.timeToNextDestination
        let distance = navigator.distanceToNextDestination
        guard time.isFinite, distance.isFinite, distance < CLLocationDistanceMax else { return }
        remaining = Remaining(seconds: time, metres: distance)
    }

    private func applyVoice() {
        session?.navigator?.voiceGuidance = muted ? .silent : .alertsAndGuidance
    }

    /// Start guidance on the previewed route: the dash and the voice begin.
    func go() {
        guard destination != nil, !guiding, let session, let navigator = session.navigator else { return }
        guiding = true
        applyVoice()
        navigator.isGuidanceActive = true
        if let provider = session.roadSnappedLocationProvider {
            provider.allowsBackgroundLocationUpdates = true
            provider.startUpdatingLocation()
        }
        status = ""
        log.add("navigation: guidance started")
        if simulateDrive, let simulator = session.locationSimulator {
            simulator.speedMultiplier = Self.simulatedSpeed
            simulator.simulateLocationsAlongExistingRoute()
            log.add("navigation: simulating the drive")
        }
    }

    /// The key the SDK was given in this run, for Google's place search.
    var searchKey: String? { hasKey ? providedKey : nil }

    /// Where the phone last was, if iOS has said; the stand-in while the
    /// app is `elsewhere`.
    var lastLocation: CLLocationCoordinate2D? { elsewhere ? Self.standIn : location.location?.coordinate }

    /// Makes a map draw this session's route and position. False while
    /// there is no session yet (none exists before the first route) or the
    /// map refuses it.
    func show(on map: GMSMapView) -> Bool {
        guard let session else { return false }
        let taken = map.enableNavigation(with: session)
        if !taken { log.add("navigation: the map did not take the session") }
        return taken
    }

    /// End guidance and clear the dash's navigation page.
    func stop() {
        arrivalTask?.cancel()
        arrivalTask = nil
        guard let session else { return }
        session.navigator?.isGuidanceActive = false
        session.navigator?.clearDestinations()
        session.roadSnappedLocationProvider?.stopUpdatingLocation()
        session.locationSimulator?.stopSimulation()
        session.isStarted = false
        let hadRoute = destination != nil
        destination = nil
        guiding = false
        finding = false
        remaining = nil
        if hadRoute {
            status = ""
            log.add("navigation: route ended")
            onEnd?()
        }
    }

    // MARK: Counting and recents

    private static func today() -> String {
        let c = Calendar.current.dateComponents([.year, .month, .day], from: Date())
        return "\(c.year ?? 0)-\(c.month ?? 0)-\(c.day ?? 0)"
    }

    private func todaysCount() -> Int {
        let defaults = UserDefaults.standard
        return defaults.string(forKey: "nav-count-day") == Self.today() ? defaults.integer(forKey: "nav-count") : 0
    }

    private func count() {
        usedToday = todaysCount() + 1
        UserDefaults.standard.set(Self.today(), forKey: "nav-count-day")
        UserDefaults.standard.set(usedToday, forKey: "nav-count")
    }

    /// The rider has moved on from whatever `status` last said.
    func clearStatus() {
        guard !finding else { return }
        status = ""
    }

    /// Saves a place under a shortcut, or clears it with nil.
    func save(_ place: Place?, as shortcut: Shortcut) {
        shortcuts[shortcut.rawValue] = place
        UserDefaults.standard.set(try? JSONEncoder().encode(shortcuts), forKey: "nav-shortcuts")
    }

    private func remember(_ place: Place) {
        guard !elsewhere else { return }
        recents.removeAll { $0 == place }
        recents.insert(place, at: 0)
        recents = Array(recents.prefix(Self.recentCount))
        UserDefaults.standard.set(try? JSONEncoder().encode(recents), forKey: "nav-recents")
    }
}

extension GoogleNavigation: GMSNavigatorListener {
    // The SDK's callbacks are read where they arrive, then handled on the
    // main actor: its documentation does not say which thread calls them.
    nonisolated func navigator(_ navigator: GMSNavigator, didUpdate navInfo: GMSNavigationNavInfo) {
        guard navInfo.navState == .enroute, let step = navInfo.currentStep else { return }
        let (maneuver, side, exit) = Self.dash(step)
        let metres = UInt32(clamping: Int(max(0, navInfo.distanceToCurrentStepMeters).rounded()))
        let road = step.simpleRoadName.isEmpty ? step.fullRoadName : step.simpleRoadName
        let left = Remaining(
            seconds: navInfo.timeToFinalDestinationSeconds, metres: navInfo.distanceToFinalDestinationMeters)
        Task { @MainActor in
            guard guiding, arrivalTask == nil else { return }
            if left != remaining { remaining = left }
            onStep?(maneuver, side, exit, metres, road)
        }
    }

    nonisolated func navigator(_ navigator: GMSNavigator, didArriveAt waypoint: GMSNavigationWaypoint) {
        Task { @MainActor in
            guard guiding, arrivalTask == nil else { return }
            log.add("navigation: arrived")
            onStep?(RS_MANEUVER_ARRIVE, RS_SIDE_NONE, 0, 0, "")
            arrivalTask = Task { [weak self] in
                try? await Task.sleep(for: Self.holdAtArrival)
                guard !Task.isCancelled else { return }
                self?.stop()
            }
        }
    }

    /// Google's manoeuvre as the dash's: a kind, the side, and for
    /// roundabouts the exit (0 if unknown). Roundabouts take the side the
    /// rider turns onto when entering (right in a counter-clockwise one);
    /// which way the dash draws each icon has not been looked at.
    nonisolated static func dash(_ step: GMSNavigationStepInfo) -> (RsManeuver, RsSide, UInt8) {
        let exit = UInt8(clamping: step.roundaboutTurnNumber)
        switch step.maneuver {
        case .depart: return (RS_MANEUVER_DEPART, RS_SIDE_NONE, 0)
        case .destination: return (RS_MANEUVER_ARRIVE, RS_SIDE_NONE, 0)
        case .destinationLeft: return (RS_MANEUVER_ARRIVE, RS_SIDE_LEFT, 0)
        case .destinationRight: return (RS_MANEUVER_ARRIVE, RS_SIDE_RIGHT, 0)
        case .straight, .nameChange, .unknown: return (RS_MANEUVER_STRAIGHT, RS_SIDE_NONE, 0)
        case .turnLeft: return (RS_MANEUVER_TURN, RS_SIDE_LEFT, 0)
        case .turnRight: return (RS_MANEUVER_TURN, RS_SIDE_RIGHT, 0)
        case .turnKeepLeft, .forkLeft: return (RS_MANEUVER_FORK, RS_SIDE_LEFT, 0)
        case .turnKeepRight, .forkRight: return (RS_MANEUVER_FORK, RS_SIDE_RIGHT, 0)
        case .turnSlightLeft: return (RS_MANEUVER_SLIGHT_TURN, RS_SIDE_LEFT, 0)
        case .turnSlightRight: return (RS_MANEUVER_SLIGHT_TURN, RS_SIDE_RIGHT, 0)
        case .turnSharpLeft: return (RS_MANEUVER_SHARP_TURN, RS_SIDE_LEFT, 0)
        case .turnSharpRight: return (RS_MANEUVER_SHARP_TURN, RS_SIDE_RIGHT, 0)
        case .turnUTurnClockwise, .onRampUTurnClockwise, .offRampUTurnClockwise:
            return (RS_MANEUVER_UTURN, RS_SIDE_RIGHT, 0)
        case .turnUTurnCounterClockwise, .onRampUTurnCounterClockwise, .offRampUTurnCounterClockwise:
            return (RS_MANEUVER_UTURN, RS_SIDE_LEFT, 0)
        case .mergeUnspecified, .mergeLeft, .mergeRight: return (RS_MANEUVER_MERGE, RS_SIDE_NONE, 0)
        case .onRampLeft, .onRampKeepLeft, .onRampSlightLeft, .onRampSharpLeft,
            .offRampLeft, .offRampKeepLeft, .offRampSlightLeft, .offRampSharpLeft:
            return (RS_MANEUVER_RAMP, RS_SIDE_LEFT, 0)
        case .onRampRight, .onRampKeepRight, .onRampSlightRight, .onRampSharpRight,
            .offRampRight, .offRampKeepRight, .offRampSlightRight, .offRampSharpRight:
            return (RS_MANEUVER_RAMP, RS_SIDE_RIGHT, 0)
        // The dash has no unsided ramp.
        case .onRampUnspecified, .offRampUnspecified: return (RS_MANEUVER_STRAIGHT, RS_SIDE_NONE, 0)
        case .roundaboutClockwise, .roundaboutStraightClockwise, .roundaboutLeftClockwise,
            .roundaboutRightClockwise, .roundaboutSlightLeftClockwise, .roundaboutSlightRightClockwise,
            .roundaboutSharpLeftClockwise, .roundaboutSharpRightClockwise, .roundaboutUTurnClockwise:
            return (RS_MANEUVER_ROUNDABOUT, RS_SIDE_LEFT, exit)
        case .roundaboutCounterClockwise, .roundaboutStraightCounterClockwise,
            .roundaboutLeftCounterClockwise, .roundaboutRightCounterClockwise,
            .roundaboutSlightLeftCounterClockwise, .roundaboutSlightRightCounterClockwise,
            .roundaboutSharpLeftCounterClockwise, .roundaboutSharpRightCounterClockwise,
            .roundaboutUTurnCounterClockwise:
            return (RS_MANEUVER_ROUNDABOUT, RS_SIDE_RIGHT, exit)
        case .roundaboutExitClockwise: return (RS_MANEUVER_ROUNDABOUT_EXIT, RS_SIDE_LEFT, 0)
        case .roundaboutExitCounterClockwise: return (RS_MANEUVER_ROUNDABOUT_EXIT, RS_SIDE_RIGHT, 0)
        case .ferryBoat, .ferryTrain: return (RS_MANEUVER_FERRY, RS_SIDE_NONE, 0)
        @unknown default: return (RS_MANEUVER_STRAIGHT, RS_SIDE_NONE, 0)
        }
    }
}
