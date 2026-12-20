import SwiftUI
import UniformTypeIdentifiers

@main
struct RoadsnitchApp: App {
    @StateObject private var model = AppModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            ContentView(
                model: model, spotify: model.spotify, dash: model.dash, sound: model.sound,
                demoRoute: model.demoRoute, navigation: model.navigation, log: model.log)
                .onOpenURL { model.spotify.handle(url: $0) }
                .background(SystemVolumeHost(volume: model.volume).frame(width: 1, height: 1).opacity(0.01))
        }
        .onChange(of: scenePhase) { _, phase in
            switch phase {
            case .active: model.spotify.connect()
            case .background where !model.keepSpotifyInBackground: model.spotify.disconnect()
            default: break
            }
        }
    }
}

struct ContentView: View {
    @ObservedObject var model: AppModel
    @ObservedObject var spotify: SpotifyController
    @ObservedObject var dash: DashLink
    @ObservedObject var sound: PressSound
    @ObservedObject var demoRoute: DemoRoute
    @ObservedObject var navigation: GoogleNavigation
    @ObservedObject var log: EventLog
    @State private var importingSound = false
    @State private var googleKey = ""

    var body: some View {
        NavigationStack {
            List {
                Section("Spotify") {
                    VStack(alignment: .leading) {
                        Text(spotify.title.isEmpty ? "Nothing playing" : spotify.title).font(.headline)
                        Text(spotify.artist).foregroundStyle(.secondary)
                    }
                    HStack(spacing: 40) {
                        Button(action: spotify.previous) { Image(systemName: "backward.fill") }
                        // One symbol for both: one that follows the state lags
                        // behind the music while the state comes back.
                        Button(action: spotify.togglePlayPause) { Image(systemName: "playpause.fill") }
                        Button(action: spotify.next) { Image(systemName: "forward.fill") }
                    }
                    .buttonStyle(.borderless).font(.title)
                    Button("Connect Spotify", action: spotify.authorize)
                    Toggle("Stay connected in background (experiment)", isOn: $model.keepSpotifyInBackground)
                    Text(spotify.status).font(.footnote).foregroundStyle(.secondary)
                }

                Section("Dash") {
                    Picker("Talk to", selection: Binding(get: { dash.slot }, set: dash.use)) {
                        ForEach(DashLink.Slot.allCases) { Text($0.title).tag($0) }
                    }
                    .pickerStyle(.segmented)
                    Text(dash.status)
                    if dash.savedDash == nil || dash.scanning {
                        Button(dash.scanning ? "Stop scanning" : "Scan for the dash") {
                            dash.scanning ? dash.stopScan() : dash.startScan()
                        }
                        ForEach(dash.found) { found in
                            Button {
                                dash.choose(found)
                            } label: {
                                HStack {
                                    Text(found.name)
                                    if found.isDash { Text("DASH").font(.caption).bold() }
                                    Spacer()
                                    Text(found.rssi.map { "\($0) dBm" } ?? "connected").foregroundStyle(.secondary)
                                }
                            }
                        }
                    } else {
                        Button("Forget this \(dash.slot == .bike ? "bike" : "fake dash") and its key",
                               role: .destructive, action: dash.forget)
                    }
                }

                Section {
                    if !navigation.hasKey {
                        SecureField("Google API key", text: $googleKey)
                        Button("Save key") {
                            navigation.saveKey(googleKey)
                            googleKey = ""
                        }
                        .disabled(googleKey.isEmpty)
                    } else if let destination = navigation.destination {
                        Text("To \(destination.name)").font(.headline)
                        Button("End route", role: .destructive, action: navigation.stop)
                    } else {
                        NavigationLink("Where to?") { PlaceSearchView(navigation: navigation) }
                    }
                    if !navigation.status.isEmpty {
                        Text(navigation.status).font(.footnote).foregroundStyle(.secondary)
                    }
                    if navigation.hasKey {
                        Toggle("Motorcycle routes, where Google has them", isOn: $navigation.motorcycleRoutes)
                        Stepper(value: $navigation.dailyLimit, in: GoogleNavigation.dailyLimitRange) {
                            Text("Destinations today: \(navigation.usedToday) of \(navigation.dailyLimit)")
                        }
                        Button("Remove Google key", role: .destructive, action: navigation.forgetKey)
                    }
                } header: {
                    Text("Navigation")
                } footer: {
                    Text(
                        "Guidance by Google Maps, on your own API key. Google's terms forbid using it with a device built into a vehicle (Maps Platform Terms 3.2.3(f)); adding a key accepts that risk to your Google Cloud account."
                    )
                }

                Section("Demo route") {
                    if demoRoute.running {
                        Button("Stop the demo route", action: demoRoute.stop)
                    } else {
                        Button("Play a demo route", action: demoRoute.start)
                    }
                }

                Section("Button sound") {
                    Toggle("Sound on handlebar presses", isOn: $sound.enabled)
                    Button("Play it", action: sound.play)
                    Button("Import a sound…") { importingSound = true }
                    if sound.custom {
                        Button("Use the default click", action: sound.useDefault)
                    }
                }
                .fileImporter(isPresented: $importingSound, allowedContentTypes: [.audio]) { result in
                    switch result {
                    case .success(let url): sound.importSound(from: url)
                    case .failure(let error): log.add("sound: import failed: \(error.localizedDescription)")
                    }
                }

                Section {
                    NavigationLink {
                        LogView(log: log)
                    } label: {
                        VStack(alignment: .leading) {
                            Text("Log")
                            Text(log.lines.last ?? "").font(.caption2.monospaced()).foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }

                SpotifyStartTest(log: log)

                Section("Build") {
                    let info = Bundle.main.infoDictionary
                    Text("Version \(info?["CFBundleShortVersionString"] as? String ?? "?") (build \(info?["CFBundleVersion"] as? String ?? "?"))")
                    Text("Rust library \(String(cString: roadsnitch_version()))")
                    // SideStore and AltStore may change the bundle ID when
                    // signing; Spotify's dashboard needs the one actually used.
                    Text("Bundle ID: \(Bundle.main.bundleIdentifier ?? "?")")
                    let sink = Bundle.main.object(forInfoDictionaryKey: "RoadsnitchLogSink") as? String ?? ""
                    Text("Live log: \(sink.isEmpty ? "off" : sink)")
                }
                .font(.footnote).foregroundStyle(.secondary)
            }
            .navigationTitle("RoadSnitch")
        }
    }
}

/// The event log on its own screen, opened at the newest line.
struct LogView: View {
    @ObservedObject var log: EventLog
    /// Lines shown; the whole log is in Share.
    static let shownLines = 1000

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 2) {
                ForEach(Array(log.lines.suffix(Self.shownLines).enumerated()), id: \.offset) { _, line in
                    Text(line).font(.caption2.monospaced()).textSelection(.enabled)
                }
            }
            .padding(.horizontal)
        }
        .scrollIndicators(.visible)
        .defaultScrollAnchor(.bottom)
        .navigationTitle("Log")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { ShareLink("Share all", item: log.text) }
    }
}



/// Test: what starts a closed Spotify from a locked phone. Each button
/// waits so the phone can be locked, then tries one way; the log records
/// what iOS answered.
struct SpotifyStartTest: View {
    let log: EventLog
    /// Time to lock the phone after a tap.
    private static let delay: Duration = .seconds(5)
    private static let spotify = "com.spotify.client"
    /// Seconds between "still inside the call" lines, and how long they go on.
    private static let watch = 3
    private static let watchFor = 15

    /// Whether the call to MediaRemote has come back.
    @MainActor private final class Returned { var value = false }

    var body: some View {
        Section {
            Button("Play to Spotify by name, flags 0") { later { await playByName(options: 0) } }
            Button("Play to Spotify by name, flags 1") { later { await playByName(options: 1) } }
            Button("Open spotify: link") { later { await openLink() } }
        } header: {
            Text("Test: start a closed Spotify")
        } footer: {
            Text("Each runs \(Self.delay.components.seconds) s after the tap, so you can lock the phone first.")
        }
    }

    private func later(_ run: @escaping @MainActor () async -> Void) {
        log.add("test: running in \(Self.delay.components.seconds) s")
        // Keeps the app running through the wait with the phone locked.
        let task = UIApplication.shared.beginBackgroundTask(withName: "spotify-start-test")
        Task { @MainActor in
            try? await Task.sleep(for: Self.delay)
            await run()
            // Room for MediaRemote's answer to arrive before iOS may
            // suspend the app.
            try? await Task.sleep(for: .seconds(3))
            UIApplication.shared.endBackgroundTask(task)
        }
    }

    private func playByName(options: UInt32) async {
        let log = log
        let label = "play to Spotify (flags \(options))"
        log.add("test: \(label): calling")
        // Off the main thread: build 18's call never returned, and this
        // keeps the app and its log working if it hangs again.
        let returned = Returned()
        DispatchQueue.global().async {
            let sent = MediaRemote.send(.play, to: Self.spotify, options: options) { error, statuses in
                Task { @MainActor in
                    log.add("test: \(label) answered: error \(error), statuses \(statuses)")
                }
            }
            Task { @MainActor in
                returned.value = true
                log.add("test: \(label) returned: \(sent.map(String.init) ?? "function missing")")
            }
        }
        for second in stride(from: Self.watch, through: Self.watchFor, by: Self.watch) {
            try? await Task.sleep(for: .seconds(Self.watch))
            if returned.value { return }
            log.add("test: \(label) still inside the call after \(second) s")
        }
    }

    private func openLink() async {
        guard let url = URL(string: "spotify:") else { return }
        let opened = await UIApplication.shared.open(url)
        log.add("test: open spotify: link from \(UIApplication.shared.applicationState == .active ? "foreground" : "background"): \(opened)")
    }
}
