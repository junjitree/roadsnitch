import CoreBluetooth
import Foundation

/// The BLE link to the Honda TFT, run the way `roadsnitch-linux show` runs
/// it (docs/protocol.md, "Connection sequence"): pair or validate, claim the
/// buttons, put the app's current page up, then report presses. Everything sent
/// and received goes to the event log.
///
/// Setup runs as a cancellable task; starting another, a disconnect, a
/// Bluetooth power change, choosing a dash or forgetting it cancels it. Of
/// each kind (read, write, subscribe, notification wait) at most one is
/// pending per characteristic: a second is refused rather than allowed to
/// replace the first. The current dash is matched by identifier, not object:
/// Core Bluetooth does not document one object per device. Callbacks for any
/// other device are logged at most, and a connection to one is dropped.
///
/// Main-actor isolated: Core Bluetooth is created with the main queue, so
/// its callbacks arrive there too.
@MainActor
final class DashLink: NSObject, ObservableObject {
    struct Found: Identifiable {
        let peripheral: CBPeripheral
        let name: String
        /// Nil for a peripheral the phone is already connected to, which a
        /// scan does not report.
        let rssi: Int?
        /// Offers the dash's security service.
        let isDash: Bool
        var id: UUID { peripheral.identifier }
    }

    enum LinkError: Error, CustomStringConvertible {
        case timeout(String)
        case missing(String)
        case failed(String)
        /// Retrying cannot help; the rider has to act on the dash.
        case needsRider(String)

        var description: String {
            switch self {
            case let .timeout(what): "timed out: \(what)"
            case let .missing(what): "missing: \(what)"
            case let .failed(what), let .needsRider(what): what
            }
        }
    }

    /// How long a read, write or expected reply may take, as in the Linux
    /// tool (`link::REPLY_TIMEOUT`).
    static let replyTimeout: Double = 3
    /// How often to look again while CoreBluetooth's queue for writes
    /// without response is full.
    static let sendPoll: UInt64 = 10_000_000
    /// After a failed setup, how long to wait before dropping the connection
    /// so it reconnects and tries again.
    static let retryDelay: Double = 10
    /// Unclaimed notifications kept per characteristic; older ones are
    /// dropped.
    static let inboxLimit = 32
    /// Failed validations in a row, across connections, before setup stops
    /// and asks the rider to re-pair: a garbled reply decodes the same as a
    /// refusal (`SessionKey::validation_result`), so one failure proves
    /// nothing.
    static let validationAttempts = 2
    /// Session keys are 16 bytes (`roadsnitch.h`: `uint8_t key[16]`).
    nonisolated static let keyLength = 16

    /// Which dash the app talks to. Each remembers its own device and key,
    /// so testing on the simulator never replaces the bike: the bike advertises
    /// only during its pairing window, so it could not be scanned for again.
    enum Slot: String, CaseIterable, Identifiable {
        case bike
        /// `roadsnitch-linux simulator` on a computer (docs/plan/08-simulator.md).
        /// Stored under the name it had first.
        case simulator = "fake"

        var id: Self { self }
        var title: String { self == .bike ? "Motorcycle" : "Simulator" }
        /// Both keep the keys they had first, so a remembered dash stays.
        fileprivate var savedKey: String { self == .bike ? "dash-peripheral-id" : "fake-dash-peripheral-id" }
    }

    private static let slotKey = "dash-slot"
    private static let restoreID = "roadsnitch-dash"

    private static func storedSlot() -> Slot {
        UserDefaults.standard.string(forKey: slotKey).flatMap(Slot.init) ?? .bike
    }

    @Published private(set) var status = "Bluetooth starting…"
    @Published private(set) var found: [Found] = []
    @Published private(set) var scanning = false
    @Published private(set) var ready = false
    @Published private(set) var slot = DashLink.storedSlot()
    @Published private(set) var savedDash = UserDefaults.standard.string(forKey: DashLink.storedSlot().savedKey)

    /// Called with an `RsFunction` value for each press once ready.
    var onFunction: ((Int32) -> Void)?
    /// Called each time the app's page is up and presses will be reported.
    var onReady: (() -> Void)?
    /// The dash that was ready is gone: the ignition is off, or the phone
    /// went out of its reach.
    var onLost: (() -> Void)?

    private let log: EventLog
    private var central: CBCentralManager!
    private var peripheral: CBPeripheral?
    private var characteristics: [CBUUID: CBCharacteristic] = [:]
    private var servicesLeft = 0

    /// Test (2026-12-20): services the bike offers that the official Android
    /// app never names. The official iPhone app reads messages out, which
    /// iOS lets no app do by itself, so the dash may hand them over here.
    /// Their characteristics are logged, read and listened to, never written.
    private static let unknownServices: Set<CBUUID> = [
        CBUUID(string: "CC036C66-E0C9-42CE-B11F-257C546C5AC2"),
        CBUUID(string: "146A0176-B46F-48E7-AB74-70A7CE1A5341"),
        CBUUID(string: "E95A363A-5A67-437A-88A4-153DBE498BF1"),
    ]
    private var probed: [CBCharacteristic] = []
    /// What a write of a screen is called in the log.
    private static let screen = "screen"
    private var sessionTask: Task<Void, Never>?
    /// Bumped by each new setup and each teardown, so delayed work from an
    /// older connection can tell it is stale.
    private var generation = 0

    private let screens = roadsnitch_screens_new()
    private var displayCapability: UInt8 = 0
    private var updating = false
    private var validationFailures = 0
    private var updateAgain = false
    /// The page is to be sent in the next round of `update`.
    private var pageDue = false

    // Pending operations, at most one per characteristic, each with a token
    // so its timeout cannot end a later operation. A write response that
    // arrives after its write timed out completes the next write on that
    // characteristic if one is pending. Notifications that arrive with no
    // waiter are logged and dropped before the next exchange; one arriving
    // between that drop and the wait is taken as its reply.
    private var reads: [CBUUID: (UUID, CheckedContinuation<Data, Error>)] = [:]
    private var writes: [CBUUID: (UUID, CheckedContinuation<Void, Error>)] = [:]
    private var subscriptions: [CBUUID: (UUID, CheckedContinuation<Void, Error>)] = [:]
    private var waiters: [CBUUID: (UUID, CheckedContinuation<Data?, Error>)] = [:]
    private var inbox: [CBUUID: [Data]] = [:]

    init(log: EventLog) {
        self.log = log
        super.init()
        central = CBCentralManager(
            delegate: self, queue: nil,
            options: [CBCentralManagerOptionRestoreIdentifierKey: Self.restoreID])
    }

    deinit { roadsnitch_screens_free(screens) }

    // MARK: Choosing a dash

    func startScan() {
        guard central.state == .poweredOn else { return }
        found.removeAll()
        scanning = true
        // iOS leaves peripherals it is already connected to out of a scan,
        // e.g. a laptop running the simulator that is also paired with the
        // phone for something else; ask for those directly.
        for p in central.retrieveConnectedPeripherals(withServices: [Rust.uuid(RS_UUID_SECURITY_SERVICE)]) {
            found.append(Found(peripheral: p, name: p.name ?? "?", rssi: nil, isDash: true))
        }
        // Unfiltered: the dash may not advertise its services.
        central.scanForPeripherals(withServices: nil)
        log.add("scan started, \(found.count) already connected")
    }

    func stopScan() {
        central.stopScan()
        scanning = false
    }

    func choose(_ dash: Found) {
        stopScan()
        endSession(LinkError.failed("dash chosen"))
        if let old = peripheral {
            old.delegate = nil
            if old.identifier != dash.id { central.cancelPeripheralConnection(old) }
        }
        UserDefaults.standard.set(dash.id.uuidString, forKey: slot.savedKey)
        savedDash = dash.id.uuidString
        validationFailures = 0
        log.add("chose \(dash.name) \(dash.id)")
        connect(dash.peripheral)
        // Already connected (e.g. restored with no dash saved): no new
        // didConnect will come, so set it up now.
        if dash.peripheral.state == .connected { beginDiscovery(dash.peripheral) }
    }

    /// Talk to the other dash: drop this one's connection and reconnect to
    /// the other's remembered device by identifier, with no scan.
    func use(_ new: Slot) {
        guard new != slot else { return }
        stopScan()
        endSession(LinkError.failed("switched to \(new.title)"))
        if let old = peripheral {
            old.delegate = nil
            central.cancelPeripheralConnection(old)
        }
        peripheral = nil
        slot = new
        UserDefaults.standard.set(new.rawValue, forKey: Self.slotKey)
        savedDash = UserDefaults.standard.string(forKey: new.savedKey)
        validationFailures = 0
        log.add("using the \(new.title.lowercased())")
        if central.state == .poweredOn { reconnectSaved() }
    }

    /// Forget the chosen dash and its session key. The dash keeps its own
    /// copy until "Reset Bluetooth pairing" on the dash. The other slot's
    /// dash and key are kept.
    func forget() {
        let old = peripheral
        peripheral = nil
        endSession(LinkError.failed("forgotten"))
        if let old {
            old.delegate = nil
            central.cancelPeripheralConnection(old)
            KeyStore.forget(old.identifier)
        }
        UserDefaults.standard.removeObject(forKey: slot.savedKey)
        validationFailures = 0
        savedDash = nil
        status = "No dash chosen"
        log.add("forgot the dash and its key")
    }

    private func connect(_ p: CBPeripheral) {
        peripheral = p
        p.delegate = self
        ready = false
        status = "Connecting…"
        // Pending until the dash is in range; iOS keeps trying.
        central.connect(p)
    }

    private func reconnectSaved() {
        guard let saved = savedDash, let id = UUID(uuidString: saved) else {
            status = "No dash chosen: scan and pick it"
            return
        }
        guard let p = central.retrievePeripherals(withIdentifiers: [id]).first else {
            status = "Saved dash unknown to iOS: forget it, then scan again"
            return
        }
        log.add("reconnecting to saved dash \(id)")
        connect(p)
    }

    /// The chosen dash, whichever object Core Bluetooth handed this
    /// callback.
    private func isCurrent(_ p: CBPeripheral) -> Bool {
        p.identifier == peripheral?.identifier
    }

    // MARK: Screens

    /// Show this track on the dash's music page (now, if the link is ready
    /// and the music page is up). Sends nothing when the page the dash shows
    /// stays the same, as with each step of a route.
    func show(app: String, title: String, artist: String, playing: Bool) {
        if roadsnitch_screens_set_track(screens, app, title, artist, playing) { redraw() }
    }

    /// List these playlists, by name, on the dash's playlists page.
    func showPlaylists(_ names: [String]) {
        let changed = Self.withCStrings(names) { roadsnitch_screens_set_playlists(screens, $0, $0.count) }
        if changed { redraw() }
    }

    /// The index, in the list last given to `showPlaylists`, of the playlist
    /// an `RS_PRESS_PLAY_PLAYLIST` press asked for.
    var playlistIndex: Int { Int(roadsnitch_screens_playlist(screens)) }

    /// Runs `body` with these strings as an array of C strings.
    private static func withCStrings<R>(_ strings: [String], _ body: ([UnsafePointer<CChar>?]) -> R) -> R {
        let copies = strings.map { strdup($0) }
        defer { copies.forEach { free($0) } }
        return body(copies.map { UnsafePointer($0) })
    }

    /// Offer these on the dash's navigation page while no route runs: the
    /// shortcuts, each a title and its place's name, then the favourite
    /// and the recent places by name.
    func showPlaces(shortcuts: [(title: String, place: String)], favorites: [String], recents: [String]) {
        let changed = Self.withCStrings(shortcuts.map(\.title)) { titles in
            Self.withCStrings(shortcuts.map(\.place)) { places in
                Self.withCStrings(favorites) { favorites in
                    Self.withCStrings(recents) { recents in
                        roadsnitch_screens_set_places(
                            screens, titles, places, titles.count, favorites, favorites.count, recents,
                            recents.count)
                    }
                }
            }
        }
        if changed { redraw() }
    }

    /// The index of the place an `RS_PRESS_START_ROUTE` press asked for, in
    /// the shortcuts, then the favourites, then the recents last given to
    /// `showPlaces`, taken as one list.
    var placeIndex: Int { Int(roadsnitch_screens_place(screens)) }

    /// On the dash's navigation page while no route runs, in place of the
    /// places: a route to this place is being found.
    func showFinding(_ place: String) {
        if roadsnitch_screens_set_finding(screens, place) { redraw() }
    }

    /// The weather the dash's weather page asked for, and the place it is
    /// for ("" if it has no name); nil if the weather could not be had.
    func showWeather(_ forecast: WeatherSource.Forecast?, place: String) {
        let hours = forecast?.hours ?? []
        let changed = hours.withUnsafeBufferPointer {
            roadsnitch_screens_set_weather(screens, place, forecast?.fahrenheit ?? false, $0.baseAddress, $0.count)
        }
        if changed { redraw() }
    }

    /// There too: two lines on why a route did not start, or nil for the
    /// places again.
    func showProblem(_ lines: (String, String)?) {
        let changed: Bool
        if let lines {
            changed = roadsnitch_screens_set_problem(screens, lines.0, lines.1)
        } else {
            changed = roadsnitch_screens_set_problem(screens, nil, nil)
        }
        if changed { redraw() }
    }

    /// How long the dash says that the voice was turned on or off.
    private static let voiceNotice: Duration = .seconds(2)
    private var voiceNoticeEnd: Task<Void, Never>?

    /// Whether the directions are spoken, for the guidance screen's right
    /// button. `say` adds a short popup saying so, for a press on the dash.
    func showVoice(_ on: Bool, say: Bool) {
        let changed = roadsnitch_screens_set_voice(screens, on, say)
        update(page: changed)
        guard say else { return }
        voiceNoticeEnd?.cancel()
        voiceNoticeEnd = Task { [weak self] in
            try? await Task.sleep(for: Self.voiceNotice)
            guard !Task.isCancelled, let self else { return }
            roadsnitch_screens_end_voice_notice(screens)
            update(page: false)
        }
    }

    /// Whether the dash's main menu offers navigation.
    func offerNavigation(_ offered: Bool) {
        if roadsnitch_screens_set_navigation(screens, offered) { redraw() }
    }

    /// Whether a near manoeuvre shows as a popup over the dash's other
    /// pages.
    func showTurnPopups(_ on: Bool) {
        roadsnitch_screens_set_turn_popups(screens, on)
        update(page: false)
    }

    /// Send the page the dash shows again, changed or not.
    func resend() {
        redraw()
    }

    /// Show the route's next manoeuvre on the dash's navigation page: an
    /// `RsManeuver`, an `RsSide`, a roundabout exit or 0, the metres to it,
    /// the road it leads onto (empty if unknown) and the seconds and metres
    /// left to the destination (0 if unknown).
    func showRoute(
        _ maneuver: RsManeuver, side: RsSide, exit: UInt8, metres: UInt32, road: String,
        leftSeconds: UInt32 = 0, leftMetres: UInt32 = 0
    ) {
        var changed = false
        guard roadsnitch_screens_set_route(
            screens, Int32(maneuver.rawValue), Int32(side.rawValue), exit, metres, road, leftSeconds, leftMetres,
            &changed)
        else {
            log.add("route step refused: manoeuvre \(maneuver.rawValue), side \(side.rawValue)")
            return
        }
        // A step that leaves the page as it is can still move the popup.
        update(page: changed)
    }

    /// No route any more: the navigation page says so.
    func clearRoute() {
        update(page: roadsnitch_screens_clear_route(screens))
    }

    /// Act on a press on the page the dash shows. Returns the command it
    /// asks for (an `RsPress`), if any, and whether the page changed. A
    /// changed page is redrawn here, unless there is a command: the caller
    /// runs it and then calls `resend`, so the page is drawn once, with
    /// what the command changed.
    func press(_ function: Int32) -> (command: Int32?, pageChanged: Bool) {
        var pageChanged = false
        let command = roadsnitch_screens_press(screens, function, &pageChanged)
        if pageChanged, command < 0 { redraw() }
        return (command >= 0 ? command : nil, pageChanged)
    }

    /// Send the current page, and the popup if it changed with it.
    private func redraw() {
        update(page: true)
    }

    /// Bring the dash up to date, one write at a time: the page if asked
    /// for, then the popup if it changed. Changes that arrive while a write
    /// is in flight collapse into a single round with the latest state.
    private func update(page: Bool) {
        if page { pageDue = true }
        guard ready else {
            // Sent once setup finishes.
            updateAgain = true
            return
        }
        if updating {
            updateAgain = true
            return
        }
        updating = true
        Task { @MainActor in
            defer { updating = false }
            repeat {
                updateAgain = false
                do {
                    if pageDue {
                        pageDue = false
                        do {
                            try await sendScreen(Rust.take(roadsnitch_screens_write(screens)))
                        } catch {
                            // Still owed: sent with the next update.
                            pageDue = true
                            throw error
                        }
                    }
                    let popup = Rust.take(roadsnitch_screens_popup_write(screens))
                    if !popup.isEmpty { try await sendScreen(popup) }
                } catch {
                    log.add("screen update failed: \(error)")
                    return
                }
            } while updateAgain && ready
        }
    }

    // MARK: The session

    private func startSession() {
        endSession(LinkError.failed("setup restarted"))
        sessionTask = Task { @MainActor in await session() }
    }

    /// Cancel the session and fail every pending operation.
    private func endSession(_ error: Error) {
        sessionTask?.cancel()
        sessionTask = nil
        generation += 1
        ready = false
        failAllPending(error)
    }

    private func session() async {
        do {
            try await secure()
            if let value = try? await read(RS_UUID_DISPLAY_CAPABILITY, "display capability") {
                displayCapability = value.first ?? 0
            } else {
                try Task.checkCancellation()
                displayCapability = 0x04
                log.add("no display capability read; assuming screens only")
            }
            for id in [RS_UUID_ASSIGNMENT_CONTROL, RS_UUID_FUNCTION_SOURCE, RS_UUID_DATA_CONTROL_POINT] {
                try await subscribe(id)
            }
            try await assign()
            for write in Rust.take(roadsnitch_screens_setup_writes(screens, displayCapability, false)) {
                try await sendScreen(write)
            }
            try Task.checkCancellation()
            ready = true
            probe()
            status = "Ready: projecting"
            log.add("ready")
            // What changed during setup was not sent yet, and a running
            // route's popup went with the old connection.
            update(page: false)
            onReady?()
        } catch is CancellationError {
            log.add("setup abandoned: the link changed")
        } catch let LinkError.needsRider(message) {
            status = message
            log.add("setup stopped: \(message)")
        } catch {
            // Torn down meanwhile: the operation failed because of that.
            guard !Task.isCancelled else {
                log.add("setup abandoned: the link changed")
                return
            }
            status = "Setup failed: \(error); retrying"
            log.add("setup failed: \(error)")
            retryLater()
        }
    }

    /// Drop the connection after `retryDelay`, unless the link changed or
    /// became ready meanwhile; the disconnect handler then reconnects.
    private func retryLater() {
        guard let p = peripheral else { return }
        let started = generation
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: UInt64(Self.retryDelay * 1_000_000_000))
            guard isCurrent(p), generation == started, !ready, p.state == .connected else { return }
            log.add("dropping the connection to retry setup")
            central.cancelPeripheralConnection(p)
        }
    }

    /// Pair if the dash's key slot is empty, else validate the saved key.
    private func secure() async throws {
        guard let peripheral else { throw LinkError.missing("peripheral") }
        let slot = try await read(RS_UUID_SECURITY_STATUS, "security status")
        let occupied = Rust.with(slot) { roadsnitch_is_secured($0, $1) }
        let key: Data
        if !occupied {
            status = "Pairing…"
            key = try await pair()
            let saved = KeyStore.save(key, for: peripheral.identifier)
            log.add(saved == errSecSuccess ? "session key saved" : "saving session key failed (\(saved))")
        } else if let saved = KeyStore.load(peripheral.identifier), saved.count == Self.keyLength {
            key = saved
        } else {
            throw LinkError.needsRider(
                "the dash holds a key this app does not have: use General → \"Reset Bluetooth pairing\" on the dash")
        }
        status = "Validating…"
        let request = key.withUnsafeBytes { Rust.take(roadsnitch_validation_request($0.bindMemory(to: UInt8.self).baseAddress)) }
        try await write(RS_UUID_SECURITY_CONTROL_POINT, request, "validation request")
        let reply = try await read(RS_UUID_SECURITY_DATA_SOURCE, "validation reply")
        var increment: UInt32 = 0
        var error = RsBytes(ptr: nil, len: 0)
        let ok = key.withUnsafeBytes { k in
            Rust.with(reply) {
                roadsnitch_validation_result(k.bindMemory(to: UInt8.self).baseAddress, $0, $1, &increment, &error)
            }
        }
        guard ok else {
            let reason = Rust.message(error)
            validationFailures += 1
            guard validationFailures >= Self.validationAttempts else {
                throw LinkError.failed("validation (\(reason))")
            }
            throw LinkError.needsRider(
                "validation failed \(validationFailures) times (\(reason)): use General → \"Reset Bluetooth pairing\" on the dash, then Forget this dash and pick it again")
        }
        validationFailures = 0
        log.add("validated (increment ID \(increment))")
    }

    /// Owns one `RsKeyExchange` and frees it; the pointer never leaves this
    /// object, so it cannot outlive it. `@unchecked Sendable` because it is
    /// created on a background task and then handed to the main actor whole;
    /// nothing uses it from two threads at once.
    private final class KeyPair: @unchecked Sendable {
        private let pointer: OpaquePointer

        init() throws {
            var error = RsBytes(ptr: nil, len: 0)
            guard let kx = roadsnitch_kx_new(&error) else {
                throw LinkError.failed("key generation: \(Rust.message(error))")
            }
            pointer = kx
        }

        deinit { roadsnitch_kx_free(pointer) }

        func request() -> Data { Rust.take(roadsnitch_kx_request(pointer)) }

        func sessionKey(from response: Data) throws -> Data {
            var key = Data(count: DashLink.keyLength)
            var error = RsBytes(ptr: nil, len: 0)
            let ok = key.withUnsafeMutableBytes { k in
                Rust.with(response) {
                    roadsnitch_kx_session_key(pointer, $0, $1, k.bindMemory(to: UInt8.self).baseAddress, &error)
                }
            }
            guard ok else { throw LinkError.failed("key exchange: \(Rust.message(error))") }
            return key
        }
    }

    private func pair() async throws -> Data {
        log.add("generating RSA key pair…")
        // Generated off the main actor: RSA key generation is slow. The link
        // may have changed meanwhile.
        let keyPair = try await Task.detached { try KeyPair() }.value
        try Task.checkCancellation()
        try await write(RS_UUID_SECURITY_CONTROL_POINT, keyPair.request(), "key exchange")
        let response = try await read(RS_UUID_SECURITY_DATA_SOURCE, "key exchange reply")
        let key = try keyPair.sessionKey(from: response)
        log.add("session key received (CRC ok)")
        return key
    }

    /// Claim the handlebar buttons, logging the dash's answer to each write.
    private func assign() async throws {
        status = "Claiming buttons…"
        var failures = 0
        for write in Rust.take(roadsnitch_assignment_writes(true)) {
            drain(RS_UUID_ASSIGNMENT_CONTROL)
            try await self.write(RS_UUID_ASSIGNMENT_CONTROL, write, "assignment")
            guard let result = try await nextNotification(RS_UUID_ASSIGNMENT_CONTROL) else {
                log.add("  no assignment result in time")
                continue
            }
            switch Rust.with(result, { roadsnitch_assignment_result($0, $1) }) {
            case 1: break
            case 0: failures += 1; log.add("  assignment refused")
            default: log.add("  unreadable assignment result")
            }
        }
        // No reply to wait for: the dash answered nothing on
        // AssignmentControl at the bike.
        try await write(RS_UUID_ASSIGNMENT_CONTROL, Rust.take(roadsnitch_assignment_end()), "assignment end")
        if failures > 0 { log.add("warning: \(failures) assignment(s) refused") }
    }

    /// Reads and listens to every probed characteristic that allows it.
    private func probe() {
        for c in probed {
            if c.properties.contains(.read) { peripheral?.readValue(for: c) }
            if !c.properties.isDisjoint(with: [.notify, .indicate]) { peripheral?.setNotifyValue(true, for: c) }
        }
    }

    private static func names(_ p: CBCharacteristicProperties) -> String {
        let all: [(CBCharacteristicProperties, String)] = [
            (.read, "read"), (.write, "write"), (.writeWithoutResponse, "write-without-response"),
            (.notify, "notify"), (.indicate, "indicate"),
        ]
        return all.filter { p.contains($0.0) }.map(\.1).joined(separator: ", ")
    }

    /// Bytes for the log. A screen carries road names and places, so only its
    /// size is logged.
    private func logged(_ value: Data, _ what: String) -> String {
        what == Self.screen ? "\(value.count) bytes" : value.hex
    }

    /// Send a screen command and log its receipt.
    private func sendScreen(_ command: Data) async throws {
        drain(RS_UUID_DATA_CONTROL_POINT)
        try await write(RS_UUID_DATA_CONTROL_POINT, command, Self.screen)
        guard let receipt = try await nextNotification(RS_UUID_DATA_CONTROL_POINT) else {
            log.add("  no receipt in time")
            return
        }
        var id: UInt8 = 0
        var status: UInt8 = 0
        if Rust.with(receipt, { roadsnitch_receipt($0, $1, &id, &status) }) {
            log.add("  receipt id \(id) status \(status)")
        }
    }

    // MARK: GATT operations

    private func characteristic(_ id: RsUuid) throws -> CBCharacteristic {
        let uuid = Rust.uuid(id)
        guard let c = characteristics[uuid] else { throw LinkError.missing("characteristic \(uuid)") }
        return c
    }

    private func read(_ id: RsUuid, _ what: String) async throws -> Data {
        try Task.checkCancellation()
        let c = try characteristic(id)
        guard reads[c.uuid] == nil else { throw LinkError.failed("busy: read \(what)") }
        let value: Data = try await withCheckedThrowingContinuation { cont in
            let token = UUID()
            reads[c.uuid] = (token, cont)
            peripheral?.readValue(for: c)
            expire(after: Self.replyTimeout) { [weak self] in
                guard let self, let p = reads[c.uuid], p.0 == token else { return }
                reads[c.uuid] = nil
                p.1.resume(throwing: LinkError.timeout("read \(what)"))
            }
        }
        log.add("← read \(what): \(value.hex)")
        return value
    }

    /// Writes without response whenever the characteristic allows it. The dash answers a write with response there
    /// with "writing is not permitted" (seen on AssignmentControl).
    private func write(_ id: RsUuid, _ value: Data, _ what: String) async throws {
        try Task.checkCancellation()
        let c = try characteristic(id)
        if c.properties.contains(.writeWithoutResponse) {
            try await writeWithoutResponse(value, to: c, what)
            return
        }
        guard writes[c.uuid] == nil else { throw LinkError.failed("busy: write \(what)") }
        log.add("→ \(what): \(logged(value, what))")
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            let token = UUID()
            writes[c.uuid] = (token, cont)
            peripheral?.writeValue(value, for: c, type: .withResponse)
            expire(after: Self.replyTimeout) { [weak self] in
                guard let self, let p = writes[c.uuid], p.0 == token else { return }
                writes[c.uuid] = nil
                p.1.resume(throwing: LinkError.timeout("write \(what)"))
            }
        }
    }

    /// CoreBluetooth drops a write without response it cannot queue, and
    /// truncates one over the limit, so both are checked first.
    private func writeWithoutResponse(_ value: Data, to c: CBCharacteristic, _ what: String) async throws {
        guard let peripheral else { throw LinkError.failed("no dash: write \(what)") }
        let limit = peripheral.maximumWriteValueLength(for: .withoutResponse)
        guard value.count <= limit else {
            throw LinkError.failed("\(what) is \(value.count) bytes; the dash takes \(limit) without response")
        }
        let deadline = Date().addingTimeInterval(Self.replyTimeout)
        while !peripheral.canSendWriteWithoutResponse {
            guard Date() < deadline else { throw LinkError.timeout("write \(what)") }
            try await Task.sleep(nanoseconds: Self.sendPoll)
        }
        log.add("→ \(what) (no response): \(logged(value, what))")
        peripheral.writeValue(value, for: c, type: .withoutResponse)
    }

    private func subscribe(_ id: RsUuid) async throws {
        try Task.checkCancellation()
        let c = try characteristic(id)
        guard subscriptions[c.uuid] == nil else { throw LinkError.failed("busy: subscribe \(c.uuid)") }
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            let token = UUID()
            subscriptions[c.uuid] = (token, cont)
            peripheral?.setNotifyValue(true, for: c)
            expire(after: Self.replyTimeout) { [weak self] in
                guard let self, let p = subscriptions[c.uuid], p.0 == token else { return }
                subscriptions[c.uuid] = nil
                p.1.resume(throwing: LinkError.timeout("subscribe \(c.uuid)"))
            }
        }
        log.add("notifications on \(c.uuid)")
    }

    /// The next notification on a characteristic, or nil after the timeout.
    /// Throws if the link goes down meanwhile.
    private func nextNotification(_ id: RsUuid) async throws -> Data? {
        try Task.checkCancellation()
        let uuid = Rust.uuid(id)
        if var queued = inbox[uuid], !queued.isEmpty {
            let first = queued.removeFirst()
            inbox[uuid] = queued
            return first
        }
        guard waiters[uuid] == nil else { throw LinkError.failed("busy: waiting on \(uuid)") }
        return try await withCheckedThrowingContinuation { cont in
            let token = UUID()
            waiters[uuid] = (token, cont)
            expire(after: Self.replyTimeout) { [weak self] in
                guard let self, let w = waiters[uuid], w.0 == token else { return }
                waiters[uuid] = nil
                w.1.resume(returning: nil)
            }
        }
    }

    /// Drop notifications nobody waited for, logging them as late.
    private func drain(_ id: RsUuid) {
        let uuid = Rust.uuid(id)
        for late in inbox[uuid] ?? [] { log.add("  late notification \(late.hex)") }
        inbox[uuid] = nil
    }

    private func expire(after seconds: Double, _ fire: @escaping @MainActor () -> Void) {
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
            fire()
        }
    }

    private func failAllPending(_ error: Error) {
        let (r, w, s, n) = (reads, writes, subscriptions, waiters)
        reads.removeAll()
        writes.removeAll()
        subscriptions.removeAll()
        waiters.removeAll()
        inbox.removeAll()
        for (_, p) in r { p.1.resume(throwing: error) }
        for (_, p) in w { p.1.resume(throwing: error) }
        for (_, p) in s { p.1.resume(throwing: error) }
        for (_, p) in n { p.1.resume(throwing: error) }
    }
}

extension DashLink: CBCentralManagerDelegate {
    nonisolated func centralManagerDidUpdateState(_ central: CBCentralManager) {
        MainActor.assumeIsolated {
            log.add("Bluetooth state \(central.state.rawValue)")
            guard central.state == .poweredOn else {
                // Connections are gone; iOS may not report them one by one.
                endSession(LinkError.failed("Bluetooth unavailable"))
                switch central.state {
                case .unauthorized: status = "Bluetooth permission denied: allow it in Settings"
                case .poweredOff: status = "Bluetooth is off"
                default: status = "Bluetooth unavailable"
                }
                return
            }
            guard let p = peripheral else {
                reconnectSaved()
                return
            }
            // Restored by iOS, or back after Bluetooth was off.
            if p.state == .connected {
                p.delegate = self
                log.add("already connected: setting up again")
                beginDiscovery(p)
            } else {
                // Fetched again by identifier: a peripheral object from before
                // a Bluetooth reset may be stale.
                reconnectSaved()
            }
        }
    }

    nonisolated func centralManager(_ central: CBCentralManager, willRestoreState dict: [String: Any]) {
        MainActor.assumeIsolated {
            let restored = dict[CBCentralManagerRestoredStatePeripheralsKey] as? [CBPeripheral] ?? []
            log.add("restored by iOS with \(restored.count) peripheral(s)")
            // Picked up in centralManagerDidUpdateState, which follows. Only
            // this slot's dash: a connection to the other is dropped when it
            // reports in (didConnect, "no longer chosen").
            if let p = restored.first(where: { $0.identifier.uuidString == savedDash }) {
                peripheral = p
                p.delegate = self
            }
        }
    }

    nonisolated func centralManager(
        _ central: CBCentralManager, didDiscover peripheral: CBPeripheral,
        advertisementData: [String: Any], rssi RSSI: NSNumber
    ) {
        MainActor.assumeIsolated {
            let services = advertisementData[CBAdvertisementDataServiceUUIDsKey] as? [CBUUID] ?? []
            let entry = Found(
                peripheral: peripheral,
                name: peripheral.name ?? advertisementData[CBAdvertisementDataLocalNameKey] as? String ?? "?",
                rssi: RSSI.intValue,
                isDash: services.contains(Rust.uuid(RS_UUID_SECURITY_SERVICE)))
            if let i = found.firstIndex(where: { $0.id == entry.id }) {
                found[i] = entry
            } else {
                found.append(entry)
            }
            // Already connected sorts as nearest.
            found.sort { ($0.isDash ? 1 : 0, $0.rssi ?? 0) > ($1.isDash ? 1 : 0, $1.rssi ?? 0) }
        }
    }

    nonisolated func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        MainActor.assumeIsolated {
            guard isCurrent(peripheral) else {
                log.add("connected to a dash no longer chosen; dropping it")
                central.cancelPeripheralConnection(peripheral)
                return
            }
            if self.peripheral !== peripheral {
                log.add("dash reported through another object; adopting it")
                self.peripheral?.delegate = nil
                self.peripheral = peripheral
                peripheral.delegate = self
            }
            log.add("connected; write limit \(peripheral.maximumWriteValueLength(for: .withResponse)) bytes")
            beginDiscovery(peripheral)
        }
    }

    /// Start over on a connected dash: fresh per-connection state, then
    /// service discovery, which starts the session when it completes.
    private func beginDiscovery(_ p: CBPeripheral) {
        endSession(LinkError.failed("setting up again"))
        characteristics.removeAll()
        probed.removeAll()
        servicesLeft = 0
        status = "Discovering services…"
        p.discoverServices(nil)
    }

    nonisolated func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        MainActor.assumeIsolated {
            log.add("connect failed: \(error?.localizedDescription ?? "?")")
            guard isCurrent(peripheral) else { return }
            status = "Connect failed; retrying"
            central.connect(peripheral)
        }
    }

    nonisolated func centralManager(
        _ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?
    ) {
        MainActor.assumeIsolated {
            log.add("disconnected: \(error?.localizedDescription ?? "by request")")
            guard isCurrent(peripheral) else { return }
            let wasReady = ready
            endSession(LinkError.failed("disconnected"))
            if wasReady { onLost?() }
            status = "Disconnected; waiting for the dash"
            // Pending until the dash is back in range.
            central.connect(peripheral)
        }
    }
}

extension DashLink: CBPeripheralDelegate {
    /// The dash dropped services while the link stayed up (the simulator
    /// restarting does this): the session's characteristics are gone, so
    /// set up again from discovery.
    nonisolated func peripheral(_ peripheral: CBPeripheral, didModifyServices invalidatedServices: [CBService]) {
        MainActor.assumeIsolated {
            guard isCurrent(peripheral) else { return }
            log.add("services changed: \(invalidatedServices.map(\.uuid.uuidString).joined(separator: ", ")); setting up again")
            beginDiscovery(peripheral)
        }
    }

    nonisolated func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        MainActor.assumeIsolated {
            guard isCurrent(peripheral) else { return }
            let services = peripheral.services ?? []
            if let error {
                log.add("service discovery failed: \(error.localizedDescription)")
            }
            guard error == nil, !services.isEmpty else {
                status = "No services found; retrying"
                retryLater()
                return
            }
            log.add("services: \(services.map(\.uuid.uuidString).joined(separator: ", "))")
            servicesLeft = services.count
            for s in services { peripheral.discoverCharacteristics(nil, for: s) }
        }
    }

    nonisolated func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        MainActor.assumeIsolated {
            guard isCurrent(peripheral) else { return }
            if let error {
                log.add("characteristics of \(service.uuid) failed: \(error.localizedDescription)")
            }
            for c in service.characteristics ?? [] { characteristics[c.uuid] = c }
            if Self.unknownServices.contains(service.uuid) {
                for c in service.characteristics ?? [] {
                    probed.append(c)
                    log.add("probe: service \(service.uuid) characteristic \(c.uuid) properties \(Self.names(c.properties))")
                }
            }
            servicesLeft -= 1
            guard servicesLeft == 0 else { return }
            log.add("\(characteristics.count) characteristics")
            startSession()
        }
    }

    nonisolated func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor c: CBCharacteristic, error: Error?) {
        MainActor.assumeIsolated {
            guard isCurrent(peripheral) else { return }
            if probed.contains(where: { $0 === c }) {
                let value = c.value ?? Data()
                let text = String(decoding: value.map { (0x20...0x7e).contains($0) ? $0 : UInt8(ascii: ".") }, as: UTF8.self)
                log.add("probe ← \(c.uuid): \(error.map { "error \($0.localizedDescription)" } ?? "\(value.hex) \"\(text)\"")")
                return
            }
            if let p = reads.removeValue(forKey: c.uuid) {
                if let error { p.1.resume(throwing: error) } else { p.1.resume(returning: c.value ?? Data()) }
                return
            }
            guard let value = c.value else { return }
            if c.uuid == Rust.uuid(RS_UUID_FUNCTION_SOURCE) {
                let function = Rust.with(value) { roadsnitch_function($0, $1) }
                log.add("press \(value.hex) → function \(function)")
                if ready { onFunction?(function) }
                return
            }
            if let w = waiters.removeValue(forKey: c.uuid) {
                log.add("← \(value.hex)")
                w.1.resume(returning: value)
                return
            }
            var queued = inbox[c.uuid, default: []]
            queued.append(value)
            if queued.count > Self.inboxLimit {
                log.add("  dropping unclaimed notification \(queued.removeFirst().hex)")
            }
            inbox[c.uuid] = queued
        }
    }

    nonisolated func peripheral(_ peripheral: CBPeripheral, didWriteValueFor c: CBCharacteristic, error: Error?) {
        MainActor.assumeIsolated {
            guard isCurrent(peripheral) else { return }
            guard let p = writes.removeValue(forKey: c.uuid) else { return }
            if let error { p.1.resume(throwing: error) } else { p.1.resume() }
        }
    }

    nonisolated func peripheral(
        _ peripheral: CBPeripheral, didUpdateNotificationStateFor c: CBCharacteristic, error: Error?
    ) {
        MainActor.assumeIsolated {
            guard isCurrent(peripheral) else { return }
            if probed.contains(where: { $0 === c }) {
                log.add("probe: listening to \(c.uuid): \(error?.localizedDescription ?? "on")")
                return
            }
            guard let p = subscriptions.removeValue(forKey: c.uuid) else { return }
            if let error { p.1.resume(throwing: error) } else { p.1.resume() }
        }
    }
}
