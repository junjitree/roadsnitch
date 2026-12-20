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

                OverrideTest(log: log)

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


/// Test: whether a play aimed at Spotify through MediaRemote's now-playing
/// override starts a Spotify that is closed, from a locked phone. A tap
/// waits so the phone can be locked, overrides, sends play, then clears the
/// override; the log records each step.
struct OverrideTest: View {
    let log: EventLog
    /// Time to lock the phone after the tap.
    private static let delay: Duration = .seconds(5)
    /// How long the override stays before it is cleared.
    private static let hold: Duration = .seconds(5)
    private static let spotify = "com.spotify.client"

    var body: some View {
        Section {
            Button("Spotify override, then play") { run() }
            Button("Clear override") {
                MediaRemote.overrideNowPlaying(nil)
                log.add("test: override cleared by hand")
            }
        } header: {
            Text("Test: start a closed Spotify")
        } footer: {
            Text("Runs \(Self.delay.components.seconds) s after the tap, so you can lock the phone first.")
        }
    }

    private func run() {
        log.add("test: override and play in \(Self.delay.components.seconds) s")
        // Keeps the app running through the waits with the phone locked.
        let task = UIApplication.shared.beginBackgroundTask(withName: "override-test")
        Task { @MainActor in
            try? await Task.sleep(for: Self.delay)
            let overridden = MediaRemote.overrideNowPlaying(Self.spotify)
            log.add("test: override to \(Self.spotify): \(overridden ? "set" : "functions missing")")
            let sent = MediaRemote.send(.play)
            log.add("test: sent play: \(sent.map(String.init) ?? "no MediaRemote")")
            try? await Task.sleep(for: Self.hold)
            MediaRemote.overrideNowPlaying(nil)
            log.add("test: override cleared")
            UIApplication.shared.endBackgroundTask(task)
        }
    }
}
