import AVFAudio
import Foundation
import Network
// The SDK predates Swift concurrency; its callbacks are moved to the main
// actor here.
@preconcurrency import SpotifyiOS
import UIKit

/// Follows and controls Spotify, three ways:
///
/// - App Remote, Spotify's SDK link to the Spotify app on this phone: fast
///   and offline, but Spotify only accepts it from a Spotify session our app
///   opened (Connect Spotify); once Spotify is closed and reopened by hand,
///   every connect fails until Connect Spotify is tapped again.
/// - The Web API (`SpotifyWebAPI`), when App Remote is not connected: works
///   however Spotify was opened, as long as it runs, but needs Premium and a
///   network, and now-playing comes from polling.
/// - iOS itself (`MediaRemote`), when the Web API finds Spotify not running
///   or has no network: iOS wakes a Spotify it suspended after a pause, as
///   for the lock screen's buttons.
///
/// Authorization goes through `SPTSessionManager` (PKCE, no server of our
/// own), and the resulting session, with its refresh token, is kept in the
/// Keychain. So when iOS wakes this app in the background for the dash, it
/// can renew the access token without the phone in hand.
///
/// Main-actor isolated: the SDK calls back on the main thread (its README);
/// session manager callbacks are moved there.
@MainActor
final class SpotifyController: NSObject, ObservableObject {
    /// Custom URL scheme Spotify returns to after authorizing; registered in
    /// project.yml and in the Spotify developer dashboard.
    static let redirectURL = URL(string: "roadsnitch://spotify-callback")!
    /// App Remote, reading and controlling playback through the Web API,
    /// and reading the user's playlists for the dash.
    static let scopes: SPTScope = [
        .appRemoteControl, .userReadPlaybackState, .userModifyPlaybackState,
        .playlistReadPrivate, .playlistReadCollaborative,
    ]
    /// UserDefaults key of the playlists last read, so the dash lists them
    /// when it wakes the app in the background.
    private static let playlistsKey = "spotify-playlists"
    private static let likedContextKey = "spotify-liked-context"
    private static let lastTrackKey = "spotify-last-track"
    /// How often now-playing is fetched from the Web API while App Remote is
    /// not connected (only while iOS lets the app run).
    static let pollInterval: TimeInterval = 5
    /// Wait after a Web API command before reading the player back, so the
    /// change has reached Spotify's servers.
    static let settleDelay: TimeInterval = 0.4
    /// Wait after a command sent through iOS before reading the player back:
    /// Spotify may have to wake up first.
    static let wakeDelay: TimeInterval = 2
    /// After a toggle meant to start a closed Spotify, how long to wait for
    /// its audio, and then for Spotify's servers to list it.
    static let startingWindow: TimeInterval = 6
    /// Spotify seen running within this long sends commands through iOS:
    /// iOS still has it as the app that played last. Long enough for a stop
    /// at lights or for fuel; iOS kept Spotify after a minute's pause.
    static let runningWindow: TimeInterval = 10 * 60
    /// After a command to a running Spotify that changes what plays, when
    /// to read the player back, each wait after the one before.
    static let runningReadDelays: [TimeInterval] = [1, 2]
    /// The SDK promises no callback for a connect attempt or a renewal;
    /// after this long without one, later attempts are allowed again.
    static let answerTimeout: Double = 15
    /// While commands go over the Web API, App Remote is tried again at
    /// most this often: it fails until Connect Spotify is tapped.
    static let remoteRetryInterval: TimeInterval = 30

    /// The most characters of a playlist's name in the music page's header,
    /// the mark of a cut included. The simulator's header ran edge to edge
    /// at 24; the TFT's width is not measured.
    static let headerLength = 18
    static let headerCut = "..."

    /// After opening Spotify, how long to wait for its servers to list the
    /// phone, and how often to look.
    static let listingWait: TimeInterval = 15
    /// After Connect Spotify, how long to stay awake for the rider to agree
    /// in Spotify. iOS gives a background task about 30 s.
    static let authorizeWait: TimeInterval = 25
    static let listingPoll: TimeInterval = 1
    /// After a toggle sent to start a closed Spotify, how long to wait for
    /// audio before sending another, and how many more to send. The first
    /// toggle launched Spotify without playing; one sent 2 s later had it
    /// playing within 0.3 s (2026-12-20).
    static let startRetryDelay: TimeInterval = 1
    static let startRetries = 2
    /// How often to check for audio while a closed Spotify starts.
    static let startAudioPoll: TimeInterval = 0.25
    private static let keychainService = "roadsnitch.spotify-session"
    private static let keychainAccount = "session"

    @Published private(set) var status = "Not connected" {
        didSet { log.add("Spotify: \(status)") }
    }
    /// The track last shown, kept across launches: a Spotify that is not
    /// playing reports nothing, and the music page opened empty.
    private struct LastTrack: Codable {
        let title: String
        let artist: String
        let context: String?
    }

    private static let lastTrack: LastTrack? = UserDefaults.standard.data(forKey: lastTrackKey)
        .flatMap { try? JSONDecoder().decode(LastTrack.self, from: $0) }

    @Published private(set) var title = SpotifyController.lastTrack?.title ?? ""
    @Published private(set) var artist = SpotifyController.lastTrack?.artist ?? ""
    @Published private(set) var paused = true
    /// The cover of the track shown, once fetched; nil until then.
    @Published private(set) var art: UIImage?
    /// What `art` was, or is being, fetched for: a track URI or a cover URL.
    private var artKey: String?
    private static let artSize = CGSize(width: 256, height: 256)
    /// The URI of the playlist or album the track plays from, if known.
    private var context: String? = SpotifyController.lastTrack?.context
    /// A playlist just picked, the context that played before it and
    /// whether Spotify has been told to play it, until Spotify then reports
    /// something else than the context before: what it reports meanwhile is
    /// the music before, and is not shown.
    private var awaited: (playlist: SpotifyWebAPI.Playlist, before: String?, sent: Bool)?
    /// The context Spotify reports while Liked Songs plays. It is not the
    /// collection URI the play request takes (seen 2026-12-20: a playlist
    /// URI of Spotify's own), so it is learnt from the first pick.
    private var likedContext = UserDefaults.standard.string(forKey: SpotifyController.likedContextKey) {
        didSet { UserDefaults.standard.set(likedContext, forKey: Self.likedContextKey) }
    }
    /// A press is starting a Spotify that was not running; until it shows
    /// up on Spotify's servers, the dash says so and its presses wait.
    @Published private(set) var starting = false
    /// A press could not start Spotify from the background: with the Apple
    /// Music app installed, iOS gives it the toggle meant for a closed
    /// Spotify. Until Spotify's servers report a player, background presses
    /// only check for one, so that they do not toggle another app. (That
    /// player may be another device of the account: see the backlog.)
    @Published private(set) var closed = false
    /// Presses from the dash reach Spotify only once it is opened on the
    /// phone; with the app on screen, `openAndPlay` can open it.
    var waitsForSpotify: Bool { closed && UIApplication.shared.applicationState != .active }
    /// Shown on the dash in place of the track while set.
    private var note: (title: String, detail: String)?
    /// A press was refused for want of headphones: the dash says so, under
    /// any other note, until a press is taken or headphones are there.
    private var wantsHeadphones = false {
        didSet { if wantsHeadphones != oldValue { publish() } }
    }
    private static let headphonesNote = (title: "Connect headphones", detail: "then press play")
    private static let setupNote = (title: "Set up Spotify", detail: "in the app's settings")
    private static let idleNote = (title: "Nothing playing", detail: "press play")

    /// Called with app name, title, artist and whether it plays, whenever
    /// one of them changes.
    var onTrack: ((String, String, String, Bool) -> Void)?
    /// The user's playlists, as the dash lists them.
    @Published private(set) var playlists: [SpotifyWebAPI.Playlist] = {
        guard let data = UserDefaults.standard.data(forKey: SpotifyController.playlistsKey) else { return [] }
        return (try? JSONDecoder().decode([SpotifyWebAPI.Playlist].self, from: data)) ?? []
    }()
    /// Silences the phone while a closed Spotify starts for a playlist.
    var volume: SystemVolume?
    /// Called with the playlists' names when the list changes.
    var onPlaylists: (([String]) -> Void)?

    private let log: EventLog
    private let web = SpotifyWebAPI()

    private static let ownClientIDKey = "spotify-client-id"

    /// The client ID of the rider's own Spotify developer app, typed into
    /// the settings: Spotify ties an ID to one bundle ID, and sideloading
    /// gives every copy its own, so a build cannot come with one. Not a
    /// secret, so it is kept with the other settings. Read once, at
    /// launch: `clientID`.
    @Published var ownClientID = UserDefaults.standard.string(forKey: SpotifyController.ownClientIDKey) ?? "" {
        didSet { UserDefaults.standard.set(ownClientID, forKey: Self.ownClientIDKey) }
    }

    /// The client ID as it was at launch, if there was one. Fixed for the
    /// app's run, since Spotify's session is set up once with it.
    let clientID: String? = {
        let own = UserDefaults.standard.string(forKey: SpotifyController.ownClientIDKey)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return own.flatMap { $0.isEmpty ? nil : $0 }
    }()

    /// Where the client ID in the settings stands, for the settings to say.
    var clientIDNote: String {
        let typed = ownClientID.trimmingCharacters(in: .whitespacesAndNewlines)
        if typed.isEmpty, clientID == nil { return "Needed before Spotify can be connected." }
        if typed == clientID { return "In use." }
        return "Close RoadSnitch (swipe it away) and open it again to use this ID, then connect Spotify."
    }

    private lazy var configuration: SPTConfiguration? = {
        guard let clientID = self.clientID else { return nil }
        let configuration = SPTConfiguration(clientID: clientID, redirectURL: Self.redirectURL)
        // Resume the last session on authorizing, so music is playing when
        // App Remote connects.
        configuration.playURI = ""
        return configuration
    }()

    private lazy var sessionManager: SPTSessionManager? = {
        guard let configuration = self.configuration else { return nil }
        let manager = SPTSessionManager(configuration: configuration, delegate: self)
        manager.session = Self.loadSession()
        return manager
    }()

    private lazy var appRemote: SPTAppRemote? = {
        guard let configuration = self.configuration else { return nil }
        let remote = SPTAppRemote(configuration: configuration, logLevel: .info)
        remote.delegate = self
        return remote
    }()

    /// A press this old is not acted on any more. A request to Spotify's
    /// servers fails within `SpotifyWebAPI.timeout`; a press that fails
    /// later waited on something else first, or was held while iOS had
    /// the app suspended.
    private static let staleAfter: TimeInterval = SpotifyWebAPI.timeout * 1.5

    private enum Command {
        case togglePlayPause, next, previous
    }

    /// The latest command that arrived while disconnected, for a session
    /// without Web API access; run on connect. One, not a queue: a burst of
    /// presses while connecting must not replay as a burst later.
    private var pending: Command?
    /// A connection attempt is in flight.
    private var connecting = false
    /// Counts connect attempts and renewals, so a timeout only ends its own.
    private var attempt = 0
    private var renewal = 0
    /// A renewal is in flight.
    private var renewing = false
    /// Web API calls waiting for the renewal in flight.
    private var renewWaiters: [CheckedContinuation<String, Error>] = []
    /// A failed connection already triggered a renewal; reset by the next
    /// successful connection, so a failure that renewing cannot fix (Spotify
    /// not running) does not loop.
    private var renewedAfterFailure = false
    private var poll: Timer?
    private var lastRemoteFailure: Date?
    /// When Spotify was last seen with a player, by its servers or App
    /// Remote.
    private var lastSeenRunning: Date?
    /// `openAndPlay` is waiting for Spotify to start.
    private var opening = false
    /// The session manager has answered `openAndPlay`'s handoff.
    private var handoffAnswered = false
    private var handoffWaiter: CheckedContinuation<Void, Never>?
    /// Counts the handoffs, so that the timer of an earlier one does not
    /// answer a later one.
    private var handoffs = 0
    /// Counts the playlist picks: a pick that is no longer the latest
    /// stops at its next step (`latest`). Not task cancellation, which
    /// would also cut short the waits of a Spotify being started.
    private var picks = 0
    /// A toggle meant to start a closed Spotify is out and Spotify is not
    /// listed yet: another such toggle would pause it again.
    private var launching = false
    /// What the dash showed before the picks under way, to go back to if
    /// the last of them does not take.
    private var beforePick: (title: String, artist: String, context: String?)?

    /// Whether iOS reports a usable network, from `pathMonitor`.
    private var online = true
    private let pathMonitor = NWPathMonitor()

    init(log: EventLog) {
        self.log = log
        super.init()
        pathMonitor.pathUpdateHandler = { [weak self] path in
            // Started on the main queue, below.
            MainActor.assumeIsolated { self?.online = path.status == .satisfied }
        }
        pathMonitor.start(queue: .main)
    }

    var connected: Bool { appRemote?.isConnected ?? false }

    /// The saved session allows the Web API fallback. Sessions authorized
    /// before it existed do not, until Connect Spotify is tapped again.
    private var webAllowed: Bool {
        sessionManager?.session?.scope.contains([.userReadPlaybackState, .userModifyPlaybackState]) ?? false
    }

    /// The saved session may read playlists. Sessions authorized before
    /// playlists existed may not, until Connect Spotify is tapped again.
    var playlistsAllowed: Bool {
        sessionManager?.session?.scope.contains(.playlistReadPrivate) ?? false
    }

    // MARK: Authorization

    /// Opens Spotify to authorize this app.
    func authorize() {
        guard let sessionManager else {
            status = "Add your Spotify client ID in Settings, under Music"
            return
        }
        handoffAnswered = false
        handoffs += 1
        // Awake while Spotify is in front, as in `openAndPlay`: suspended,
        // this app lost the token request, and with it the scopes just
        // agreed to ("network connection was lost", 2026-12-20).
        let task = UIApplication.shared.beginBackgroundTask(withName: "authorize Spotify")
        sessionManager.initiateSession(with: Self.scopes, options: .default, campaign: nil)
        Task {
            await handoffAnswer(within: Self.authorizeWait)
            UIApplication.shared.endBackgroundTask(task)
        }
    }

    /// Hands Spotify's redirect back into the app to the session manager.
    func handle(url: URL) {
        _ = sessionManager?.application(UIApplication.shared, open: url, options: [:])
    }

    private static func loadSession() -> SPTSession? {
        guard let data = Keychain.load(service: keychainService, account: keychainAccount) else { return nil }
        return try? NSKeyedUnarchiver.unarchivedObject(ofClass: SPTSession.self, from: data)
    }

    private func store(_ session: SPTSession) {
        do {
            let data = try NSKeyedArchiver.archivedData(withRootObject: session, requiringSecureCoding: true)
            let result = Keychain.save(data, service: Self.keychainService, account: Self.keychainAccount)
            if result != errSecSuccess { log.add("Spotify: saving session failed (\(result))") }
        } catch {
            log.add("Spotify: archiving session failed: \(error.localizedDescription)")
        }
    }

    // MARK: Connection

    /// Connect App Remote, renewing the access token first if it expired.
    func connect() {
        guard let appRemote else {
            pending = nil
            return
        }
        guard !appRemote.isConnected, !connecting, !renewing else { return }
        guard let session = sessionManager?.session else {
            pending = nil
            status = "Not authorized: tap Connect Spotify"
            return
        }
        if session.isExpired {
            renew()
            return
        }
        appRemote.connectionParameters.accessToken = session.accessToken
        connecting = true
        attempt += 1
        let thisAttempt = attempt
        status = "Connecting…"
        appRemote.connect()
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.answerTimeout) { [weak self] in
            guard let self else { return }
            MainActor.assumeIsolated {
                guard self.connecting, self.attempt == thisAttempt, !appRemote.isConnected else { return }
                self.connecting = false
                self.pending = nil
                self.status = "Connection attempt got no answer"
                self.startPolling()
            }
        }
    }

    private func renew() {
        guard !renewing, let sessionManager, sessionManager.session != nil else { return }
        renewing = true
        renewal += 1
        let thisRenewal = renewal
        status = "Renewing access…"
        sessionManager.renewSession()
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.answerTimeout) { [weak self] in
            guard let self else { return }
            MainActor.assumeIsolated {
                guard self.renewing, self.renewal == thisRenewal else { return }
                self.renewing = false
                self.pending = nil
                self.status = "Renewal got no answer"
                // The presses waiting on this are dropped, not sent late
                // through iOS: each is `answerTimeout` old by now, and
                // there may be several.
                self.finishRenewal(.failure(SpotifyWebAPI.Failure.unauthorized))
            }
        }
    }

    private func finishRenewal(_ result: Result<String, Error>) {
        let waiters = renewWaiters
        renewWaiters.removeAll()
        for waiter in waiters { waiter.resume(with: result) }
    }

    /// The current access token, renewed first if it expired.
    private func freshToken() async throws -> String {
        guard let session = sessionManager?.session else { throw SpotifyWebAPI.Failure.unauthorized }
        if !session.isExpired { return session.accessToken }
        return try await withCheckedThrowingContinuation { continuation in
            renewWaiters.append(continuation)
            renew()
        }
    }

    // MARK: Now playing from the Web API

    private func startPolling() {
        guard webAllowed, poll == nil, !connected else { return }
        poll = Timer.scheduledTimer(withTimeInterval: Self.pollInterval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.refreshFromWeb() }
        }
        refreshFromWeb()
    }

    private func stopPolling() {
        poll?.invalidate()
        poll = nil
    }

    private func refreshFromWeb() {
        Task { await readPlayer() }
    }

    /// Reads the player from the Web API into the published state; true if
    /// Spotify reported one. No player means Spotify is not running, so it
    /// shows as paused, keeping the last track; a Spotify that iOS just
    /// started can play for a while before it reports to its servers.
    @discardableResult
    private func readPlayer() async -> Bool {
        do {
            let token = try await freshToken()
            guard let player = try await web.player(token: token) else {
                // Not while a pick waits for its first report: this one
                // carries no news of it.
                if awaited == nil {
                    show(title: title, artist: artist, playing: false, context: context, via: "web, no player")
                }
                return false
            }
            seen()
            show(title: player.title, artist: player.artist, playing: player.playing,
                 context: player.context, via: "web")
            loadArt(from: player.art)
            lastSeenRunning = Date()
            return true
        } catch {
            log.add("Spotify (web): reading the player failed: \(error.localizedDescription)")
            return false
        }
    }

    // MARK: Playback

    /// Run a command over App Remote if connected, else through iOS if there
    /// is no network or Spotify was seen running moments ago, else over the
    /// Web API (trying App Remote again for next time), else once App Remote
    /// connects. While Spotify waits to be opened, a press from the
    /// background goes nowhere unless Spotify's servers list it again.
    private func perform(_ command: Command) {
        log.add("press: \(command)")
        wantsHeadphones = false
        if waitsForSpotify {
            let pressed = Date()
            Task {
                // `readPlayer` clears `closed` once Spotify is listed.
                if !(await readPlayer()) {
                    log.add("press ignored: Spotify is closed; open it on the phone")
                } else if Date().timeIntervalSince(pressed) < Self.staleAfter {
                    route(command)
                } else {
                    log.add("press: \(command) dropped, \(Int(Date().timeIntervalSince(pressed))) s old")
                }
            }
            return
        }
        route(command)
    }

    /// The routes in order, as `perform` describes them.
    private func route(_ command: Command) {
        if connected {
            remote(command)
        } else if !online {
            // Straight to iOS: trying Spotify's servers first only adds the
            // time iOS takes to fail the request.
            Task { await viaSystem(command, .offline("iOS reports no network")) }
        } else if let seen = lastSeenRunning, Date().timeIntervalSince(seen) < Self.runningWindow {
            // Local, no round trips to Spotify's servers.
            Task { await viaSystem(command, .running) }
            retryRemote()
        } else if webAllowed {
            Task { await webCommand(command) }
            retryRemote()
        } else {
            pending = command
            connect()
        }
    }

    /// Tries App Remote again for the next command, at most every
    /// `remoteRetryInterval` while it keeps failing.
    private func retryRemote() {
        if lastRemoteFailure.map({ Date().timeIntervalSince($0) > Self.remoteRetryInterval }) ?? true {
            connect()
        }
    }

    /// A press that would have started the music was not taken, because
    /// it would have played from the phone's speaker: say so on the dash.
    func refuseWithoutHeadphones() { wantsHeadphones = true }

    /// Headphones are connected, or no longer asked for.
    func headphonesFound() { wantsHeadphones = false }

    func togglePlayPause() { perform(.togglePlayPause) }
    func next() { perform(.next) }
    func previous() { perform(.previous) }

    private func remote(_ command: Command) {
        guard let player = appRemote?.playerAPI else { return }
        switch command {
        case .togglePlayPause:
            // Asks Spotify for its state first: right after a connect,
            // `paused` has not been updated yet.
            player.getPlayerState { [weak self] result, error in
                guard let self else { return }
                MainActor.assumeIsolated {
                    guard let state = result as? SPTAppRemotePlayerState else {
                        self.remoteFailed(command, error)
                        return
                    }
                    if state.isPaused {
                        player.resume(self.callback)
                    } else {
                        player.pause(self.callback)
                    }
                }
            }
        case .next: player.skip(toNext: fallbackOnFailure(command))
        case .previous: player.skip(toPrevious: fallbackOnFailure(command))
        }
    }

    private func fallbackOnFailure(_ command: Command) -> SPTAppRemoteCallback {
        { [weak self] _, error in
            guard let error else { return }
            MainActor.assumeIsolated { self?.remoteFailed(command, error) }
        }
    }

    /// Spotify cuts the direct link some time after a pause, and a press can
    /// land just as it goes (seen at the bike: the press was lost). A skip
    /// that fails, and a play or pause whose question for Spotify's state
    /// fails, is taken as not done and sent again through iOS; a skip that
    /// went through and still reported failure would skip twice. A play or
    /// pause that fails after the state was read only sets the status.
    private func remoteFailed(_ command: Command, _ error: Error?) {
        log.add("Spotify (app): \(command) failed (\(error?.localizedDescription ?? "no answer")); sending through iOS")
        Task { await viaSystem(command, .running) }
    }

    private func webCommand(_ command: Command) async {
        let pressed = Date()
        do {
            let token = try await freshToken()
            switch command {
            case .togglePlayPause:
                // From the state already known, not read first: one round
                // trip to Spotify's servers instead of two. If that state was
                // stale, Spotify refuses ("Restriction violated") and the
                // other command is the right one.
                let play = paused
                do {
                    try await web.send(play ? .play : .pause, token: token)
                } catch SpotifyWebAPI.Failure.http(403, _) {
                    log.add("Spotify (web): known state was stale; sending the other command")
                    try await web.send(play ? .pause : .play, token: token)
                }
            case .next: try await web.send(.next, token: token)
            case .previous: try await web.send(.previous, token: token)
            }
            log.add("Spotify (web): sent \(command) in \(Int(Date().timeIntervalSince(pressed) * 1000)) ms")
            try? await Task.sleep(nanoseconds: UInt64(Self.settleDelay * 1_000_000_000))
            refreshFromWeb()
        } catch SpotifyWebAPI.Failure.noActiveDevice {
            guard Date().timeIntervalSince(pressed) < Self.staleAfter else {
                log.add("press: \(command) dropped, \(Int(Date().timeIntervalSince(pressed))) s old")
                return
            }
            if command == .togglePlayPause, UIApplication.shared.applicationState == .active {
                // On screen, the Connect handoff opens Spotify whichever
                // app iOS would give a toggle to.
                openAndPlay()
            } else {
                await viaSystem(command, .notRunning)
            }
        } catch let failure as SpotifyWebAPI.Failure {
            status = "Command failed (web): \(failure)"
        } catch {
            // No answer from Spotify's servers: no network. A request can
            // also fail long after the press, held while iOS had the app
            // suspended: that press is old news and is dropped.
            guard Date().timeIntervalSince(pressed) < Self.staleAfter else {
                log.add("press: \(command) dropped, \(Int(Date().timeIntervalSince(pressed))) s old")
                return
            }
            await viaSystem(command, .offline(error.localizedDescription))
        }
    }

    /// Why a command goes through iOS instead of the Web API.
    private enum SystemRoute: CustomStringConvertible {
        /// Spotify was seen running moments ago: iOS's commands are local,
        /// so faster than the Web API's round trips.
        case running
        /// Spotify's servers find Spotify not running, so it is not playing.
        case notRunning
        /// Spotify's servers could not be reached; Spotify may be playing.
        case offline(String)

        var description: String {
            switch self {
            case .running: "Spotify is running"
            case .notRunning: "Spotify is not running"
            case .offline(let reason): "no network (\(reason))"
            }
        }
    }

    /// Opens Spotify through the Connect handoff, which resumes playback
    /// (`playURI`) and returns to this app, and, as a backup, plays on the
    /// phone through the Web API once Spotify's servers list it. Only while
    /// this app is on screen: iOS does not let a background app open
    /// another. The handoff uses the Spotify app only: its web fallback
    /// showed and dropped a login sheet while Spotify was starting, and App
    /// Remote's `authorizeAndPlayURI` ended in a browser login page.
    private func openAndPlay() {
        guard let sessionManager else { return }
        // Presses while Spotify opens would open it again and send more
        // plays: one opening at a time.
        guard !opening else {
            log.add("Spotify: press ignored, Spotify is opening")
            return
        }
        opening = true
        handoffAnswered = false
        handoffs += 1
        log.add("Spotify: opening Spotify through Connect, Web API play as backup")
        status = "Opening Spotify…"
        // Keeps this app running while Spotify is in front.
        let task = UIApplication.shared.beginBackgroundTask(withName: "open Spotify and play")
        sessionManager.initiateSession(with: Self.scopes, options: .clientOnly, campaign: nil)
        Task {
            await playOnPhoneWhenListed()
            // Awake until Spotify hands back: suspended earlier, this app
            // lost the handoff's token request ("network connection was
            // lost", 2026-12-20) and Spotify asked to authorize again.
            await handoffAnswer(within: Self.listingWait)
            opening = false
            UIApplication.shared.endBackgroundTask(task)
        }
    }

    /// The phone among the devices Spotify's servers list, if it is there.
    private func listedPhone(token: String) async throws -> (id: String, name: String)? {
        let devices = try await web.devices(token: token)
        guard let phone = devices.first(where: { $0.type == "Smartphone" && !$0.is_restricted }),
              let id = phone.id
        else { return nil }
        return (id, phone.name)
    }

    /// True once the play went to the phone.
    @discardableResult
    private func playOnPhoneWhenListed() async -> Bool {
        let opened = Date()
        while Date().timeIntervalSince(opened) < Self.listingWait {
            try? await Task.sleep(nanoseconds: UInt64(Self.listingPoll * 1_000_000_000))
            do {
                let token = try await freshToken()
                guard let phone = try await listedPhone(token: token) else { continue }
                do {
                    try await web.play(on: phone.id, token: token)
                } catch SpotifyWebAPI.Failure.http(403, _) {
                    // "Restriction violated": the handoff's resume got there
                    // first and Spotify already plays.
                }
                log.add("Spotify (web): listed after \(Int(Date().timeIntervalSince(opened))) s; playing on \(phone.name)")
                try? await Task.sleep(nanoseconds: UInt64(Self.settleDelay * 1_000_000_000))
                await readPlayer()
                return true
            } catch {
                status = "Playing after opening Spotify failed: \(error)"
                return false
            }
        }
        status = "Spotify did not show up: press play in Spotify"
        return false
    }

    // MARK: Playlists

    /// Reads the user's playlists for the dash. Kept from the last read
    /// until then, so the list is there with the phone locked.
    func refreshPlaylists() {
        guard playlistsAllowed else {
            log.add("Spotify: playlists not allowed by this session; tap Connect Spotify")
            return
        }
        Task {
            do {
                let token = try await freshToken()
                // Liked Songs first: it is no playlist to Spotify's API, and
                // the list is the only way to it from the dash.
                let liked = try await web.likedSongs(token: token)
                let read = [liked] + (try await web.playlists(token: token))
                log.add("Spotify (web): Liked Songs and \(read.count - 1) playlists")
                guard read != playlists else { return }
                playlists = read
                UserDefaults.standard.set(try JSONEncoder().encode(read), forKey: Self.playlistsKey)
                onPlaylists?(read.map(\.name))
            } catch {
                log.add("Spotify (web): reading playlists failed: \(error)")
            }
        }
    }

    /// Plays the playlist at this index of `playlists`, starting Spotify
    /// first if it is not running.
    func playPlaylist(at index: Int) {
        guard playlists.indices.contains(index) else {
            log.add("press: playlist \(index + 1), not in the list of \(playlists.count)")
            return
        }
        log.add("press: playlist \(index + 1) of \(playlists.count)")
        wantsHeadphones = false
        let playlist = playlists[index]
        // The playlist's name over empty lines until Spotify reports a
        // track from it: the music page showed the song before meanwhile,
        // also from reads still under way for earlier presses (2026-12-20).
        // A pick still under way blanked the lines already: go back to
        // what showed before it, not to that.
        picks += 1
        let pick = picks
        let before = beforePick ?? (title: title, artist: artist, context: context)
        beforePick = before
        awaited = (playlist, before.context, false)
        context = playlist.uri
        title = ""
        artist = ""
        publish()
        Task {
            do {
                try await play(playlist, pick: pick)
                // One early read still showed the track before: the dash
                // kept it for 5 s (2026-12-20).
                await readBack()
            } catch {
                // A later pick owns the state now.
                guard pick == picks else { return }
                status = "Playlist failed: \(error)"
            }
            guard pick == picks else { return }
            beforePick = nil
            // Never reported: show whatever Spotify does play.
            if awaited?.playlist == playlist {
                log.add("Spotify: the picked playlist was not reported playing")
                awaited = nil
                // The pick did not take: what showed before it, unless the
                // read below finds Spotify on something else.
                (title, artist, context) = (before.title, before.artist, before.context)
                publish()
                await readPlayer()
            }
        }
    }

    /// Reads the player for the dash after a command that changes it.
    /// Spotify tells its servers of the change shortly after acting on it:
    /// read soon, then again in case that was before the update.
    private func readBack() async {
        for delay in Self.runningReadDelays {
            try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
            await readPlayer()
        }
    }

    /// True if Spotify is already on this playlist, which then carries on
    /// where it is (resumed if paused) and is not started again.
    private func carriesOn(_ playlist: SpotifyWebAPI.Playlist, pick: Int, token: String) async throws -> Bool {
        guard let player = try await web.player(token: token) else { return false }
        try latest(pick)
        guard plays(playlist, in: player.context) else {
            log.add("Spotify (web): on \(player.context ?? "no playlist"), not the one picked")
            // What a Spotify started for this pick resumed is the music
            // before too.
            awaited?.before = player.context
            return false
        }
        if !player.playing { try await web.send(.play, token: token) }
        try latest(pick)
        awaited?.sent = true
        log.add("Spotify (web): already on this playlist; not restarted")
        return true
    }

    /// Throws if a later pick has been made since this one.
    private func latest(_ pick: Int) throws {
        if pick != picks { throw CancellationError() }
    }

    private func play(_ playlist: SpotifyWebAPI.Playlist, pick: Int) async throws {
        do {
            let token = try await freshToken()
            if try await carriesOn(playlist, pick: pick, token: token) { return }
            try await web.play(context: playlist.uri, on: nil, token: token)
            try latest(pick)
            awaited?.sent = true
            log.add("Spotify (web): playlist sent")
            return
        } catch SpotifyWebAPI.Failure.noActiveDevice {
            // From the background the toggle below could go to another
            // app (`closed`): the dash already says to open Spotify.
            guard !waitsForSpotify else {
                log.add("Spotify: closed; the playlist is not started")
                return
            }
            try latest(pick)
            log.add("Spotify: not active; starting it for the playlist")
        }
        // Spotify resumes what it last played; the playlist replaces that
        // once the phone is listed and can be addressed. Silent until then,
        // so the rider does not hear seconds of the wrong music; the volume
        // comes back however this ends.
        let unsilence = volume?.silence()
        defer { unsilence?() }
        if UIApplication.shared.applicationState == .active {
            openAndPlay()
        } else {
            await viaSystem(.togglePlayPause, .notRunning)
        }
        let started = Date()
        while !closed, Date().timeIntervalSince(started) < Self.listingWait {
            // A later pick sends its own.
            try latest(pick)
            let token = try await freshToken()
            if let phone = try await listedPhone(token: token) {
                // What Spotify resumed may be this playlist: sending it
                // again started the song a second time (2026-12-20).
                if try await carriesOn(playlist, pick: pick, token: token) { return }
                try latest(pick)
                try await web.play(context: playlist.uri, on: phone.id, token: token)
                try latest(pick)
                awaited?.sent = true
                log.add("Spotify (web): playlist sent to \(phone.name) after \(Int(Date().timeIntervalSince(started))) s")
                // Let the playlist take over before the volume comes back.
                try? await Task.sleep(nanoseconds: UInt64(Self.settleDelay * 1_000_000_000))
                return
            }
            try? await Task.sleep(nanoseconds: UInt64(Self.listingPoll * 1_000_000_000))
        }
        try latest(pick)
        status = "Playlist not started: Spotify did not show up"
    }

    /// Returns once the session manager answers the handoff, or after
    /// `wait`.
    private func handoffAnswer(within wait: TimeInterval) async {
        guard !handoffAnswered else { return }
        await withCheckedContinuation { continuation in
            // One handoff at a time: a second one takes over the answer.
            handoffWaiter?.resume()
            handoffWaiter = continuation
            let handoff = handoffs
            Task {
                try? await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000))
                guard handoff == handoffs else { return }
                if handoffWaiter != nil { log.add("Spotify: no answer to the handoff; going on") }
                answerHandoff()
            }
        }
    }

    private func answerHandoff() {
        handoffAnswered = true
        handoffWaiter?.resume()
        handoffWaiter = nil
    }

    /// Hands the command to iOS, as the lock screen's buttons do: iOS wakes
    /// a suspended Spotify for it, which neither App Remote nor the Web API
    /// can (see `MediaRemote`).
    private func viaSystem(_ command: Command, _ route: SystemRoute) async {
        // Two presses, or two playlist picks, can each find Spotify not
        // running: a second toggle would pause what the first is starting,
        // until Spotify is listed or given up on.
        var launches = false
        if case .notRunning = route { launches = command == .togglePlayPause }
        if launches {
            guard !launching else {
                log.add("Spotify (iOS): already being started; no second toggle")
                return
            }
            launching = true
        }
        defer { if launches { launching = false } }
        let action: MediaRemote.Command
        switch (command, route) {
        case (.togglePlayPause, .notRunning):
            // A toggle starts a closed Spotify from a locked phone, as long
            // as the Apple Music app is not installed to take it instead;
            // a single play did not (tests 2026-12-20).
            action = .togglePlayPause
        case (.togglePlayPause, .running), (.togglePlayPause, .offline):
            // Spotify may be playing; iOS's toggle goes by iOS's own state,
            // which follows each command at once.
            action = .togglePlayPause
        case (.next, _): action = .nextTrack
        case (.previous, _): action = .previousTrack
        }
        let sent = MediaRemote.send(action)
        guard sent == true else {
            status = "Command failed: \(route), and iOS refused it (\(sent.map(String.init) ?? "no MediaRemote"))"
            return
        }
        log.add("Spotify (iOS): sent \(action) for \(command); \(route)")
        status = "Sent through iOS"
        if action == .togglePlayPause {
            switch route {
            case .running, .offline:
                // iOS does not say what the toggle did, and Spotify's
                // servers take about a second to: show the other state at
                // once, and let the read-back put it right if the state
                // known here was stale.
                paused.toggle()
                publish()
            case .notRunning:
                guard await heardStarting() else { return }
            }
        }
        switch route {
        case .offline:
            // No servers to read the player back from.
            return
        case .running:
            await readBack()
            return
        case .notRunning:
            break
        }
        // A closed Spotify takes longer to start than a suspended one to
        // wake: read the player until it shows up.
        let sentAt = Date()
        var listed = false
        repeat {
            try? await Task.sleep(nanoseconds: UInt64(Self.wakeDelay * 1_000_000_000))
            listed = await readPlayer()
        } while !listed && Date().timeIntervalSince(sentAt) < Self.startingWindow
        guard command == .togglePlayPause else { return }
        if listed {
            log.add("Spotify: listed \(Int(Date().timeIntervalSince(sentAt))) s after it was heard")
        } else {
            // The audio was another app's: with Apple Music installed, it
            // takes the toggle.
            log.add("Spotify: not listed \(Int(Self.startingWindow)) s after audio started")
            waitToBeOpened()
        }
    }

    /// After the toggle meant to start a closed Spotify: holds presses under
    /// "Starting Spotify..." (one would toggle it off again) until another
    /// app's audio plays, sending the toggle again every `startRetryDelay`
    /// of silence, up to `startRetries` times. False if none plays within
    /// `startingWindow`; the dash then says to open Spotify.
    private func heardStarting() async -> Bool {
        starting = true
        note = ("Starting Spotify...", "")
        publish()
        let sentAt = Date()
        var retries = 0
        var audible = false
        while !audible, Date().timeIntervalSince(sentAt) < Self.startingWindow {
            try? await Task.sleep(nanoseconds: UInt64(Self.startAudioPoll * 1_000_000_000))
            audible = AVAudioSession.sharedInstance().isOtherAudioPlaying
            // Only into silence: once Spotify plays, a toggle would pause it.
            let waited = Date().timeIntervalSince(sentAt)
            if !audible, retries < Self.startRetries, waited >= Self.startRetryDelay * Double(retries + 1) {
                retries += 1
                let again = MediaRemote.send(.togglePlayPause)
                log.add("Spotify (iOS): no audio after \(String(format: "%.1f", waited)) s; sent the toggle again (\(again.map(String.init) ?? "no MediaRemote"))")
            }
        }
        starting = false
        guard audible else {
            log.add("Spotify: no audio \(Int(Self.startingWindow)) s after the toggle")
            waitToBeOpened()
            return false
        }
        let seconds = String(format: "%.1f", Date().timeIntervalSince(sentAt))
        log.add("Spotify: audio started after \(seconds) s")
        note = nil
        paused = false
        publish()
        return true
    }

    /// A press could not start Spotify: the dash says to open it, and
    /// presses from the background only check for it (`waitsForSpotify`).
    private func waitToBeOpened() {
        closed = true
        note = ("Open Spotify on phone", "then press play")
        paused = true
        publish()
    }

    /// App Remote's completion callback for commands.
    private var callback: SPTAppRemoteCallback {
        { [weak self] _, error in
            MainActor.assumeIsolated { self?.report(error) }
        }
    }

    private func report(_ error: Error?) {
        if let error {
            status = "Command failed: \(error.localizedDescription)"
        }
    }

    /// Spotify is running: presses go to it again, and the dash shows the
    /// track.
    private func seen() {
        guard closed else { return }
        closed = false
        note = nil
        log.add("Spotify: running again")
        publish()
    }

    /// Send what the dash should show: the note if there is one, else the
    /// track.
    func publish() {
        // Headed by the playlist it plays from, if it is one of the rider's.
        let header = playlists.first { plays($0, in: context) }.map { Self.header($0.name) } ?? "Spotify"
        if let note = note ?? (wantsHeadphones ? Self.headphonesNote : nil) {
            onTrack?(header, note.title, note.detail, !paused)
        } else if title.isEmpty {
            // No track was ever shown: Spotify was not set up yet, or has
            // played nothing since.
            let empty = sessionManager?.session == nil ? Self.setupNote : Self.idleNote
            onTrack?(header, empty.title, empty.detail, !paused)
        } else {
            // The screen has no play or pause button to show the state by.
            onTrack?(header, title, paused ? "Paused" : artist, !paused)
        }
    }

    /// The name of the rider's playlist the track plays from, if it is one.
    var playlistName: String? { playlists.first { plays($0, in: context) }?.name }

    /// Whether this context, as the player reports it, is this playlist.
    private func plays(_ playlist: SpotifyWebAPI.Playlist, in context: String?) -> Bool {
        guard let context else { return false }
        return context == playlist.uri || (playlist.isLikedSongs && context == likedContext)
    }

    /// A playlist's name as a header: cut to `headerLength` characters, the
    /// cut marked, so that it stays clear of the screen's edges.
    private static func header(_ name: String) -> String {
        guard name.count > headerLength else { return name }
        let kept = name.prefix(headerLength - headerCut.count)
        return kept.trimmingCharacters(in: .whitespaces) + headerCut
    }

    /// Fetches the cover Spotify's servers list for the track shown.
    private func loadArt(from url: URL?) {
        guard let url, artKey != url.absoluteString else { return }
        artKey = url.absoluteString
        Task {
            guard let (data, _) = try? await URLSession.shared.data(from: url), let image = UIImage(data: data),
                  artKey == url.absoluteString
            else { return }
            art = image
        }
    }

    /// Fetches the cover of the track shown from the Spotify app.
    private func loadArt(of track: SPTAppRemoteTrack) {
        let uri = track.uri
        guard artKey != uri else { return }
        artKey = uri
        appRemote?.imageAPI?.fetchImage(forItem: track, with: Self.artSize) { [weak self] image, _ in
            guard let image = image as? UIImage else { return }
            Task { @MainActor in
                guard let self, self.artKey == uri else { return }
                self.art = image
            }
        }
    }

    private func show(title: String, artist: String, playing: Bool, context: String?, via source: String) {
        if let awaited {
            // Still the music before, unless the pick was of that itself.
            guard awaited.sent, context != awaited.before || plays(awaited.playlist, in: context) else { return }
            self.awaited = nil
            // Whatever follows a pick of Liked Songs is how Spotify reports
            // it, unless that is one of the rider's playlists.
            if awaited.playlist.isLikedSongs, let context, !playlists.contains(where: { $0.uri == context }),
               context != likedContext {
                likedContext = context
                log.add("Spotify: Liked Songs is reported as \(context)")
            }
        }
        let changed = title != self.title || artist != self.artist || playing != !paused
            || context != self.context
        guard changed else { return }
        // Another track: its cover is fetched by whoever reported it.
        if title != self.title || artist != self.artist {
            art = nil
            artKey = nil
        }
        self.title = title
        self.artist = artist
        self.context = context
        paused = !playing
        // Music that plays was started somehow: nothing left to ask for.
        if playing { wantsHeadphones = false }
        log.add("Spotify (\(source)): \(playing ? "playing" : "paused") \(title) — \(artist)")
        if let data = try? JSONEncoder().encode(LastTrack(title: title, artist: artist, context: context)) {
            UserDefaults.standard.set(data, forKey: Self.lastTrackKey)
        }
        publish()
    }
}

extension SpotifyController: SPTSessionManagerDelegate {
    nonisolated func sessionManager(manager _: SPTSessionManager, didInitiate session: SPTSession) {
        DispatchQueue.main.async { [self] in
            MainActor.assumeIsolated {
                store(session)
                answerHandoff()
                refreshPlaylists()
                status = "Authorized"
                publish()
                // Already linked (Connect tapped again): connect() does
                // nothing, so say so here.
                if connected { status = "Connected" } else { connect() }
            }
        }
    }

    nonisolated func sessionManager(manager _: SPTSessionManager, didRenew session: SPTSession) {
        DispatchQueue.main.async { [self] in
            MainActor.assumeIsolated {
                store(session)
                renewing = false
                status = "Access renewed"
                finishRenewal(.success(session.accessToken))
                connect()
            }
        }
    }

    nonisolated func sessionManager(manager _: SPTSessionManager, didFailWith error: Error) {
        DispatchQueue.main.async { [self] in
            MainActor.assumeIsolated {
                renewing = false
                pending = nil
                answerHandoff()
                status = "Authorization failed: \(error.localizedDescription)"
                // "Error 1" only says authorization failed; Spotify puts the
                // reason in the underlying error.
                if let underlying = (error as NSError).userInfo[NSUnderlyingErrorKey] as? NSError {
                    log.add("Spotify: authorization failure cause: \(underlying.domain) \(underlying.code): \(underlying.localizedDescription) \(underlying.userInfo)")
                }
                finishRenewal(.failure(error))
            }
        }
    }
}

extension SpotifyController: SPTAppRemoteDelegate {
    nonisolated func appRemoteDidEstablishConnection(_ appRemote: SPTAppRemote) {
        MainActor.assumeIsolated {
            connecting = false
            status = "Connected"
            seen()
            renewedAfterFailure = false
            lastRemoteFailure = nil
            stopPolling()
            appRemote.playerAPI?.delegate = self
            appRemote.playerAPI?.subscribe(toPlayerState: callback)
            if let command = pending {
                pending = nil
                remote(command)
            }
        }
    }

    nonisolated func appRemote(_: SPTAppRemote, didFailConnectionAttemptWithError error: Error?) {
        MainActor.assumeIsolated {
            // An attempt the watchdog already gave up on: a newer one may be
            // in flight, so this failure is not its answer.
            guard connecting else {
                log.add("Spotify: late connection failure ignored: \(error?.localizedDescription ?? "unknown error")")
                return
            }
            connecting = false
            lastRemoteFailure = Date()
            let reason = error?.localizedDescription ?? "unknown error"
            if webAllowed {
                log.add("Spotify: direct link failed (\(reason)); using the Web API")
                status = "Web control (tap Connect Spotify for the direct link)"
            } else {
                status = "Connection failed: \(reason)"
            }
            startPolling()
            // Perhaps an access token Spotify no longer accepts: renew once
            // and retry; give up on queued commands otherwise.
            if sessionManager?.session != nil, !renewing, !renewedAfterFailure {
                renewedAfterFailure = true
                renew()
            } else {
                pending = nil
            }
        }
    }

    nonisolated func appRemote(_: SPTAppRemote, didDisconnectWithError error: Error?) {
        MainActor.assumeIsolated {
            connecting = false
            status = error.map { "Disconnected: \($0.localizedDescription)" } ?? "Disconnected"
            if error != nil {
                // Spotify dropped the link: it may have been closed, so the
                // next press asks Spotify's servers instead of trusting that
                // it runs.
                lastSeenRunning = nil
            }
            startPolling()
        }
    }
}

extension SpotifyController: SPTAppRemotePlayerStateDelegate {
    nonisolated func playerStateDidChange(_ playerState: SPTAppRemotePlayerState) {
        MainActor.assumeIsolated {
            lastSeenRunning = Date()
            show(title: playerState.track.name, artist: playerState.track.artist.name,
                 playing: !playerState.isPaused, context: playerState.contextURI.absoluteString, via: "app")
            loadArt(of: playerState.track)
        }
    }
}
