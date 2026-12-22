import AVFAudio
import CoreLocation
import Foundation

/// Wires the sources to the dash: track changes redraw the dash's music
/// page and route steps its navigation page, and presses move between pages
/// through the main menu and act on the page shown.
@MainActor
final class AppModel: ObservableObject {
    let log = EventLog()
    let spotify: SpotifyController
    let dash: DashLink
    let volume: SystemVolume
    let sound: PressSound
    let demoRoute = DemoRoute()
    let navigation: GoogleNavigation
    let weather: WeatherSource

    /// Experiment: Spotify asks apps to disconnect in the background; riding
    /// with a locked phone needs the opposite. Off restores Spotify's advice.
    @Published var keepSpotifyInBackground =
        UserDefaults.standard.object(forKey: "keep-spotify-in-background") as? Bool ?? true
    {
        didSet { UserDefaults.standard.set(keepSpotifyInBackground, forKey: "keep-spotify-in-background") }
    }

    /// The voice is being turned on or off by a press on the dash, which
    /// then says so; a change on the phone is not announced there.
    private var voiceFromDash = false

    /// Presses on the dash start no music, and the directions are not
    /// spoken, while the sound would come out of the phone's own speaker.
    /// The buttons on the phone are not held to it.
    @Published var requireHeadphones = UserDefaults.standard.object(forKey: "require-headphones") as? Bool ?? true {
        didSet {
            UserDefaults.standard.set(requireHeadphones, forKey: "require-headphones")
            outputChanged()
        }
    }
    private var lacksHeadphones: Bool { requireHeadphones && !AudioOutput.headphones }
    private var outputObserver: NSObjectProtocol?
    /// What `outputChanged` last logged, so that it logs changes only.
    private var loggedOutput = ""

    /// The music pauses when the bike is gone and plays again when it is
    /// back.
    @Published var ignitionMusic = UserDefaults.standard.object(forKey: "ignition-music") as? Bool ?? true {
        didSet { UserDefaults.standard.set(ignitionMusic, forKey: "ignition-music") }
    }
    /// How long the dash must stay gone before the music pauses: a link
    /// that drops and comes straight back is not the ignition. Coming back
    /// takes longer than this to be ready, so a dash that is connected
    /// again and being set up counts as back (`DashLink.settingUp`).
    private static let ignitionGrace: Duration = .seconds(3)
    private var bikeGone: Task<Void, Never>?
    /// The music was paused because the bike went, so it is owed a resume.
    private var pausedForBike = false

    /// A manoeuvre coming up shows as a bar across the dash's other pages.
    @Published var turnPopups = UserDefaults.standard.object(forKey: "dash-turn-popups") as? Bool ?? true {
        didSet {
            UserDefaults.standard.set(turnPopups, forKey: "dash-turn-popups")
            dash.showTurnPopups(turnPopups)
        }
    }

    init() {
        spotify = SpotifyController(log: log)
        dash = DashLink(log: log)
        volume = SystemVolume(log: log)
        sound = PressSound(log: log)
        navigation = GoogleNavigation(log: log)
        weather = WeatherSource(log: log)
        spotify.volume = volume
        log.add("roadsnitch, Rust library \(String(cString: roadsnitch_version()))")
        spotify.onTrack = { [weak self] app, title, artist, playing in
            self?.dash.show(app: app, title: title, artist: artist, playing: playing)
        }
        spotify.onPlaylists = { [weak self] names in self?.dash.showPlaylists(names) }
        dash.showPlaylists(spotify.playlists.map(\.name))
        dash.onFunction = { [weak self] function in self?.handle(function) }
        demoRoute.onStep = { [weak self] step, metres in
            self?.dash.showRoute(step.maneuver, side: step.side, exit: step.exit, metres: metres, road: step.road)
        }
        demoRoute.onEnd = { [weak self] in self?.dash.clearRoute() }
        navigation.onStep = { [weak self] maneuver, side, exit, metres, road, left in
            self?.dash.showRoute(
                maneuver, side: side, exit: exit, metres: metres, road: road,
                leftSeconds: AppModel.whole(left?.seconds), leftMetres: AppModel.whole(left?.metres))
        }
        navigation.onEnd = { [weak self] in
            self?.dash.clearRoute()
            self?.dash.showProblem(nil)
        }
        navigation.onNotice = { [weak self] notice in
            switch notice {
            case .finding(let place): self?.dash.showFinding(place)
            case .problem(let line1, let line2): self?.dash.showProblem((line1, line2))
            case nil: self?.dash.showProblem(nil)
            }
        }
        navigation.onVoice = { [weak self] on in
            guard let self else { return }
            dash.showVoice(on, say: voiceFromDash)
        }
        dash.showVoice(!navigation.muted, say: false)
        navigation.onPlaces = { [weak self] in self?.showPlaces() }
        showPlaces()
        dash.showTurnPopups(turnPopups)
        // Woken in the background by the dash: fetch now-playing for its
        // screen without waiting for the app to be opened.
        dash.onReady = { [weak self] in
            self?.spotify.connect()
            self?.bikeBack()
        }
        dash.onLost = { [weak self] in self?.bikeLost() }
        outputObserver = NotificationCenter.default.addObserver(
            forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.outputChanged() }
        }
        outputChanged()
    }

    /// Headphones came or went, or are no longer asked for.
    private func outputChanged() {
        let lacks = lacksHeadphones
        let output = "audio: out through \(AudioOutput.names)\(lacks ? "; no headphones" : "")"
        if output != loggedOutput {
            loggedOutput = output
            log.add(output)
        }
        navigation.silenced = lacks
        if !lacks { spotify.headphonesFound() }
    }

    /// The dash is gone. If it stays gone and Spotify plays, pause it.
    private func bikeLost() {
        bikeGone?.cancel()
        guard ignitionMusic else { return }
        bikeGone = Task { [weak self] in
            try? await Task.sleep(for: Self.ignitionGrace)
            // Spotify's own music only: with another app heard and Spotify
            // paused, the toggle would start Spotify.
            guard !Task.isCancelled, let self, !dash.ready, !dash.settingUp, AudioOutput.audible, !spotify.paused
            else { return }
            log.add("bike gone: pausing the music")
            pausedForBike = true
            spotify.togglePlayPause()
        }
    }

    /// The dash is back. Play again what `bikeLost` paused, unless
    /// something plays already or it would play from the phone's speaker.
    private func bikeBack() {
        bikeGone?.cancel()
        guard pausedForBike else { return }
        pausedForBike = false
        guard ignitionMusic, !AudioOutput.audible, !lacksHeadphones else { return }
        log.add("bike back: playing the music again")
        spotify.togglePlayPause()
    }

    private func showPlaces() {
        let places = navigation.dashPlaces
        dash.showPlaces(
            shortcuts: places.shortcuts.map { (title: $0.title, place: $0.place.name) },
            favorites: places.favorites.map(\.name), recents: places.recents.map(\.name))
    }

    /// A length or a time as the dash takes it: whole, and 0 if unknown.
    private static func whole(_ value: Double?) -> UInt32 {
        guard let value, value.isFinite, value > 0 else { return 0 }
        return UInt32(clamping: Int(value.rounded()))
    }

    private func handle(_ function: Int32) {
        if function == Int32(RS_FUNCTION_MODE_APP.rawValue) {
            // The rider switched the dash to the app: redraw.
            spotify.publish()
            dash.resend()
            return
        }
        let (command, pageChanged) = dash.press(function)
        guard let command else {
            if pageChanged {
                sound.play()
            } else {
                log.add("press \(function) does nothing on this page")
            }
            return
        }
        let music = [RS_PRESS_TOGGLE_PLAY_PAUSE, RS_PRESS_NEXT_TRACK, RS_PRESS_PREVIOUS_TRACK]
            .map { Int32($0.rawValue) }
        // A playlist picked is held to what a play press is: it starts
        // music too.
        let starts = music.contains(command) || command == Int32(RS_PRESS_PLAY_PLAYLIST.rawValue)
        if starts, spotify.starting {
            // No sound: the press was not taken, and the dash says why.
            log.add("press \(function): ignored while Spotify starts")
            if pageChanged { dash.resend() }
            return
        }
        // With music playing a press pauses or skips; into silence it would
        // start the music, on the phone's speaker.
        if starts, lacksHeadphones, !AudioOutput.audible {
            log.add("press \(function): not taken without headphones")
            spotify.refuseWithoutHeadphones()
            if pageChanged { dash.resend() }
            return
        }
        if music.contains(command), spotify.waitsForSpotify {
            // No sound: the press only goes through if the rider has opened
            // Spotify meanwhile, and the dash says to.
            switch command {
            case Int32(RS_PRESS_TOGGLE_PLAY_PAUSE.rawValue): spotify.togglePlayPause()
            case Int32(RS_PRESS_PREVIOUS_TRACK.rawValue): spotify.previous()
            default: spotify.next()
            }
            return
        }
        // Commands reconnect Spotify first if needed (SpotifyController).
        switch command {
        // The command before the sound: starting audio took about 25 ms at
        // the bike.
        case Int32(RS_PRESS_TOGGLE_PLAY_PAUSE.rawValue): spotify.togglePlayPause(); sound.play()
        case Int32(RS_PRESS_NEXT_TRACK.rawValue): spotify.next(); sound.play()
        case Int32(RS_PRESS_PREVIOUS_TRACK.rawValue): spotify.previous(); sound.play()
        case Int32(RS_PRESS_PLAY_PLAYLIST.rawValue): spotify.playPlaylist(at: dash.playlistIndex); sound.play()
        case Int32(RS_PRESS_VOLUME_UP.rawValue): volume.up(); sound.play()
        case Int32(RS_PRESS_VOLUME_DOWN.rawValue): volume.down(); sound.play()
        case Int32(RS_PRESS_TOGGLE_VOICE.rawValue):
            // The dash says what the press did; `onVoice` draws the button.
            voiceFromDash = true
            navigation.muted.toggle()
            voiceFromDash = false
            sound.play()
        case Int32(RS_PRESS_START_ROUTE.rawValue):
            let places = navigation.dashPlaces.all
            guard places.indices.contains(dash.placeIndex) else {
                log.add("press \(function): no place \(dash.placeIndex) to route to")
                break
            }
            navigation.start(to: places[dash.placeIndex], fromDash: true)
            sound.play()
        case Int32(RS_PRESS_FETCH_WEATHER.rawValue):
            // Where the route goes while one runs, else where the phone is.
            let destination = navigation.guiding ? navigation.destination : nil
            Task {
                let position: CLLocationCoordinate2D?
                if let destination {
                    position = destination.coordinate
                } else {
                    position = await navigation.freshLocation()
                }
                weather.fetch(at: position) { [weak self] forecast in
                    self?.dash.showWeather(forecast, place: destination?.name ?? "")
                }
            }
            sound.play()
        case Int32(RS_PRESS_END_ROUTE.rawValue):
            demoRoute.stop()
            navigation.stop()
            sound.play()
        default:
            log.add("press \(function): unknown command \(command)")
        }
        if pageChanged { dash.resend() }
    }
}
