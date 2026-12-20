import AVFAudio
import Foundation
import MediaPlayer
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
    /// App Remote, plus reading and controlling playback through the Web API.
    static let scopes: SPTScope = [.appRemoteControl, .userReadPlaybackState, .userModifyPlaybackState]
    /// How often now-playing is fetched from the Web API while App Remote is
    /// not connected (only while iOS lets the app run).
    static let pollInterval: TimeInterval = 5
    /// Wait after a Web API command before reading the player back, so the
    /// change has reached Spotify's servers.
    static let settleDelay: TimeInterval = 0.4
    /// Wait after a command sent through iOS before reading the player back:
    /// Spotify may have to wake up first.
    static let wakeDelay: TimeInterval = 2
    /// After a command through iOS, how long to keep reading the player
    /// back: starting a closed Spotify takes seconds.
    static let startingWindow: TimeInterval = 6
    /// Spotify seen running within this long sends commands through iOS:
    /// iOS still has it as the app that played last. Long enough for a stop
    /// at lights or for fuel; iOS kept Spotify after a minute's pause. It
    /// does not keep a Spotify swiped away (tests 2026-12-20, see the plan).
    static let runningWindow: TimeInterval = 10 * 60
    /// After a command through iOS to a running Spotify, when to read the
    /// player back, each wait after the one before.
    static let runningReadDelays: [TimeInterval] = [1, 2]
    /// After a command through iOS, when to log what else plays, each wait
    /// after the one before: a command iOS gave to another app shows there.
    static let otherAudioChecks: [TimeInterval] = [1, 2]
    /// The SDK promises no callback for a connect attempt or a renewal;
    /// after this long without one, later attempts are allowed again.
    static let answerTimeout: Double = 15
    /// While commands go over the Web API, App Remote is tried again at
    /// most this often: it fails until Connect Spotify is tapped.
    static let remoteRetryInterval: TimeInterval = 30

    /// After opening Spotify, how long to wait for its servers to list the
    /// phone, and how often to look.
    static let listingWait: TimeInterval = 15
    static let listingPoll: TimeInterval = 1
    /// UserDefaults key of the phone's Spotify Connect device ID, as last
    /// listed.
    static let phoneDeviceKey = "spotify-phone-device"
    nonisolated static let spotifyBundleID = "com.spotify.client"
    /// After the handoff's answer, how long to watch for the play it
    /// resumes: 0.2 s after it on 2026-12-20, undoing `warmUp`'s pause.
    static let handoffResumeWait: TimeInterval = 3
    private static let keychainService = "roadsnitch.spotify-session"
    private static let keychainAccount = "session"

    @Published private(set) var status = "Not connected" {
        didSet { log.add("Spotify: \(status)") }
    }
    @Published private(set) var title = ""
    @Published private(set) var artist = ""
    @Published private(set) var paused = true
    /// A press is starting a Spotify that was not running; until it shows
    /// up on Spotify's servers, the dash says so and its presses wait.
    @Published private(set) var starting = false
    /// A press could not start Spotify from the background: from a locked
    /// phone iOS starts it for no command, and a second play went to Apple
    /// Music (2026-12-20). Until Spotify is seen, background presses only
    /// check whether the rider has opened it.
    @Published private(set) var closed = false
    /// Presses from the dash reach Spotify only once it is opened on the
    /// phone; with the app on screen, `openAndPlay` can open it.
    var waitsForSpotify: Bool { closed && UIApplication.shared.applicationState != .active }
    /// Shown on the dash in place of the track while set.
    private var note: (title: String, detail: String)?

    /// Called with app name, title, artist and whether it plays, whenever
    /// one of them changes.
    var onTrack: ((String, String, String, Bool) -> Void)?

    private let log: EventLog
    private let web = SpotifyWebAPI()

    /// From the `SpotifyClientID` Info.plist key, filled from the
    /// SPOTIFY_CLIENT_ID build setting at build time.
    let clientID: String? = {
        let id = Bundle.main.object(forInfoDictionaryKey: "SpotifyClientID") as? String
        return id?.isEmpty == false ? id : nil
    }()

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

    // MARK: Authorization

    /// Opens Spotify to authorize this app.
    func authorize() {
        guard let sessionManager else {
            status = "No Spotify client ID in this build"
            return
        }
        sessionManager.initiateSession(with: Self.scopes, options: .default, campaign: nil)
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

    func disconnect() {
        guard let appRemote, appRemote.isConnected else { return }
        appRemote.disconnect()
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
                show(title: title, artist: artist, playing: false, via: "web, no player")
                return false
            }
            seen()
            show(title: player.title, artist: player.artist, playing: player.playing, via: "web")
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
        if waitsForSpotify {
            Task {
                // `readPlayer` clears `closed` once Spotify is listed.
                if await readPlayer() {
                    route(command)
                } else {
                    log.add("press ignored: Spotify is closed; open it on the phone")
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
    /// land just as it goes (seen at the bike: the press was lost). A failed
    /// command is taken as not done and sent again through iOS; a skip that
    /// went through and still reported failure would skip twice.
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
            if command == .togglePlayPause, UIApplication.shared.applicationState == .active {
                // On screen, App Remote can open Spotify and play; iOS's
                // play goes to Apple Music when iOS has lost track of
                // Spotify.
                openAndPlay()
            } else {
                if command == .togglePlayPause, await startClosedSpotify() { return }
                await viaSystem(command, .notRunning)
            }
        } catch let failure as SpotifyWebAPI.Failure {
            status = "Command failed (web): \(failure)"
        } catch {
            // No answer from Spotify's servers: no network, or a token
            // renewal that could not reach them.
            await viaSystem(command, .offline(error.localizedDescription))
        }
    }

    /// Experiments: ways a press from the background might start a closed
    /// Spotify, each logged; true if Spotify ended up playing. Neither has
    /// worked yet (see the backlog).
    private func startClosedSpotify() async -> Bool {
        // A play addressed to the phone as Spotify last listed it, though it
        // is not listed now.
        if let id = UserDefaults.standard.string(forKey: Self.phoneDeviceKey) {
            do {
                let token = try await freshToken()
                try await web.play(on: id, token: token)
                log.add("Spotify: play to the remembered phone was accepted")
                try? await Task.sleep(nanoseconds: UInt64(Self.wakeDelay * 1_000_000_000))
                if await readPlayer() { return true }
                log.add("Spotify: accepted, but no player after \(Int(Self.wakeDelay)) s")
            } catch {
                log.add("Spotify: play to the remembered phone failed: \(error)")
            }
        } else {
            log.add("Spotify: no remembered phone to address")
        }
        // iOS's private launch of an app by its bundle ID.
        let opened = await Task.detached { AppLauncher.open(Self.spotifyBundleID) }.value
        log.add("Spotify: launch by bundle ID: \(opened.map(String.init) ?? "no such call")")
        guard opened == true else { return false }
        return await playOnPhoneWhenListed()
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
    /// With this app on screen and Spotify not running, opens Spotify,
    /// plays and pauses at once, so that iOS counts Spotify as the app that
    /// played last. From a locked phone a press can only resume that app:
    /// with Spotify closed it went to Apple Music, and every way to aim a
    /// command at Spotify failed (tests 2026-12-20, see the plan).
    func warmUp() {
        guard sessionManager != nil, online, webAllowed, !opening, !connected else { return }
        Task {
            // A player means Spotify runs on some device; leave it be.
            guard !(await readPlayer()), UIApplication.shared.applicationState == .active else { return }
            log.add("Spotify: not running; starting it paused, ready for the dash")
            openAndPlay(thenPause: true)
        }
    }

    private func openAndPlay(thenPause: Bool = false) {
        guard let sessionManager else { return }
        // Presses while Spotify opens would open it again and send more
        // plays: one opening at a time.
        guard !opening else {
            log.add("Spotify: press ignored, Spotify is opening")
            return
        }
        opening = true
        handoffAnswered = false
        log.add("Spotify: opening Spotify through Connect, Web API play as backup")
        status = "Opening Spotify…"
        // Keeps this app running while Spotify is in front.
        let task = UIApplication.shared.beginBackgroundTask(withName: "open Spotify and play")
        sessionManager.initiateSession(with: Self.scopes, options: .clientOnly, campaign: nil)
        Task {
            let played = await playOnPhoneWhenListed()
            if played, thenPause { await pauseOncePlaying(within: Self.listingWait) }
            // Awake until Spotify hands back: suspended earlier, this app
            // lost the handoff's token request ("network connection was
            // lost", 2026-12-20) and Spotify asked to authorize again.
            await handoffAnswer()
            if played, thenPause { await pauseOncePlaying(within: Self.handoffResumeWait) }
            opening = false
            UIApplication.shared.endBackgroundTask(task)
        }
    }

    /// True once the play went to the phone.
    @discardableResult
    private func playOnPhoneWhenListed() async -> Bool {
        let opened = Date()
        while Date().timeIntervalSince(opened) < Self.listingWait {
            try? await Task.sleep(nanoseconds: UInt64(Self.listingPoll * 1_000_000_000))
            do {
                let token = try await freshToken()
                let devices = try await web.devices(token: token)
                guard let phone = devices.first(where: { $0.type == "Smartphone" && !$0.is_restricted }),
                      let id = phone.id
                else { continue }
                UserDefaults.standard.set(id, forKey: Self.phoneDeviceKey)
                do {
                    try await web.play(on: id, token: token)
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

    /// Pauses as soon as Spotify's servers report it playing: a pause that
    /// reaches them before the play would be undone by it, as they lag
    /// commands by up to seconds.
    private func pauseOncePlaying(within window: TimeInterval) async {
        let started = Date()
        while Date().timeIntervalSince(started) < window {
            do {
                let token = try await freshToken()
                if let player = try await web.player(token: token), player.playing {
                    try await web.send(.pause, token: token)
                    log.add("Spotify: paused after \(Int(Date().timeIntervalSince(started))) s of play")
                    try? await Task.sleep(nanoseconds: UInt64(Self.settleDelay * 1_000_000_000))
                    await readPlayer()
                    return
                }
            } catch {
                log.add("Spotify: pausing after the start failed: \(error.localizedDescription)")
                return
            }
            try? await Task.sleep(nanoseconds: UInt64(Self.listingPoll * 1_000_000_000))
        }
        log.add("Spotify: not seen playing within \(Int(window)) s; left as is")
    }

    /// Returns once the session manager answers the handoff, or after
    /// `listingWait`.
    private func handoffAnswer() async {
        guard !handoffAnswered else { return }
        await withCheckedContinuation { continuation in
            handoffWaiter = continuation
            Task {
                try? await Task.sleep(nanoseconds: UInt64(Self.listingWait * 1_000_000_000))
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
        let action: MediaRemote.Command
        switch (command, route) {
        case (.togglePlayPause, .notRunning):
            // Play, not a toggle: Spotify is not playing, and while it
            // starts a second press must not undo the first. iOS does not
            // tell this app whether anything plays (it answered "not
            // playing" while Spotify played), so the app cannot choose.
            action = .play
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
        if case .notRunning = route, action == .play {
            starting = true
            note = ("Starting Spotify...", "")
            publish()
        }
        status = "Sent through iOS"
        Task {
            for delay in Self.otherAudioChecks {
                try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
                logOtherAudio(after: command)
            }
        }
        switch route {
        case .offline:
            // No servers to read the player back from.
            return
        case .running:
            // Spotify tells its servers of the change shortly after acting
            // on it; read soon for the dash, then again in case that was
            // before the update.
            for delay in Self.runningReadDelays {
                try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
                await readPlayer()
            }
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
        guard starting else { return }
        starting = false
        if listed {
            note = nil
            log.add("Spotify: started after \(Int(Date().timeIntervalSince(sentAt))) s")
        } else {
            // Another play from a locked phone would go to Apple Music.
            closed = true
            note = ("Open Spotify on phone", "then press play")
            log.add("Spotify: not listed \(Int(Self.startingWindow)) s after play; waiting for it to be opened")
            paused = true
        }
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

    /// Logs whether audio from another app plays, and Apple Music's own
    /// state if the app may read it: iOS sends a command it cannot give
    /// Spotify to the app it elected instead, Apple Music so far. Reads
    /// Apple Music only with library access already granted, so that no
    /// permission prompt appears.
    private func logOtherAudio(after command: Command) {
        let other = AVAudioSession.sharedInstance().isOtherAudioPlaying
        let appleMusic: String
        if MPMediaLibrary.authorizationStatus() == .authorized {
            switch MPMusicPlayerController.systemMusicPlayer.playbackState {
            case .playing: appleMusic = "playing"
            case .paused: appleMusic = "paused"
            case .stopped: appleMusic = "stopped"
            case .interrupted: appleMusic = "interrupted"
            case .seekingForward, .seekingBackward: appleMusic = "seeking"
            @unknown default: appleMusic = "unknown"
            }
        } else {
            appleMusic = "not read (no library access)"
        }
        log.add("after \(command): other app's audio \(other ? "playing" : "silent"); Apple Music \(appleMusic)")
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
        if let note {
            onTrack?("Spotify", note.title, note.detail, !paused)
        } else {
            onTrack?("Spotify", title, artist, !paused)
        }
    }

    private func show(title: String, artist: String, playing: Bool, via source: String) {
        let changed = title != self.title || artist != self.artist || playing != !paused
        guard changed else { return }
        self.title = title
        self.artist = artist
        paused = !playing
        log.add("Spotify (\(source)): \(playing ? "playing" : "paused") \(title) — \(artist)")
        publish()
    }
}

extension SpotifyController: SPTSessionManagerDelegate {
    nonisolated func sessionManager(manager _: SPTSessionManager, didInitiate session: SPTSession) {
        DispatchQueue.main.async { [self] in
            MainActor.assumeIsolated {
                store(session)
                answerHandoff()
                status = "Authorized"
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
                // it runs. A swiped-away Spotify took a toggle through iOS
                // as "running" and Apple Music played (2026-12-20).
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
                 playing: !playerState.isPaused, via: "app")
        }
    }
}
