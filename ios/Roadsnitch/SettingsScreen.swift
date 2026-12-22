import SwiftUI
import UniformTypeIdentifiers

/// Everything set up at home rather than used on the bike: saved places,
/// the bike, Spotify, the Google key, the button sound, and what is only
/// for testing.
struct SettingsScreen: View {
    @ObservedObject var model: AppModel
    @ObservedObject var spotify: SpotifyController
    @ObservedObject var dash: DashLink
    @ObservedObject var sound: PressSound
    @ObservedObject var demoRoute: DemoRoute
    @ObservedObject var navigation: GoogleNavigation
    @ObservedObject var log: EventLog
    /// Set to have the map pick a place for a shortcut.
    @Binding var setting: GoogleNavigation.Shortcut?
    @Environment(\.dismiss) private var dismiss
    @State private var importingSound = false
    @State private var googleKey = ""

    var body: some View {
        NavigationStack {
            List {
                Group {
                    if navigation.hasKey {
                        Section("Saved places") {
                            ForEach(GoogleNavigation.Shortcut.allCases) { shortcut in
                                let place = navigation.shortcuts[shortcut.rawValue]
                                LabeledContent {
                                    Text(place?.name ?? "Not set")
                                } label: {
                                    Label(shortcut.title, systemImage: shortcut.icon)
                                }
                                Button(place == nil ? "Set \(shortcut.title) on the map…" : "Change \(shortcut.title)…") {
                                    setting = shortcut
                                    dismiss()
                                }
                                if place != nil {
                                    Button("Clear \(shortcut.title)", role: .destructive) {
                                        navigation.save(nil, as: shortcut)
                                    }
                                    .foregroundStyle(Theme.red)
                                }
                            }
                        }
                    }

                    Section("Bike") {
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
                                .foregroundStyle(Theme.red)
                        }
                    }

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
                        Text(spotify.status).font(.footnote).foregroundStyle(.secondary)
                        TextField("Your own Spotify client ID (optional)", text: $spotify.ownClientID)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        Text(
                            "Empty uses the one this build came with, which only works for whoever made the build. "
                                + "Used from the next time the app is opened; connect Spotify again after changing it."
                        )
                        .font(.footnote).foregroundStyle(.secondary)
                        if spotify.playlistsAllowed {
                            Button("Refresh playlists (\(spotify.playlists.count) on the dash)", action: spotify.refreshPlaylists)
                        } else {
                            Text("Tap Connect Spotify once more to put your playlists on the dash.")
                                .font(.footnote).foregroundStyle(.secondary)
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
                        }
                        if !navigation.status.isEmpty {
                            Text(navigation.status).font(.footnote).foregroundStyle(.secondary)
                        }
                        if navigation.hasKey {
                            Toggle("Motorcycle routes, where Google has them", isOn: $navigation.motorcycleRoutes)
                            Toggle("Show a coming turn over the dash's other pages", isOn: $model.turnPopups)
                            Stepper(value: $navigation.dailyLimit, in: GoogleNavigation.dailyLimitRange) {
                                Text("Destinations today: \(navigation.usedToday) of \(navigation.dailyLimit)")
                            }
                            Button("Remove Google key", role: .destructive, action: navigation.forgetKey)
                                .foregroundStyle(Theme.red)
                        }
                    } header: {
                        Text("Navigation")
                    } footer: {
                        Text(
                            "Guidance by Google Maps, on your own API key. Google's terms forbid using it with a device built into a vehicle (Maps Platform Terms 3.2.3(f)); adding a key accepts that risk to your Google Cloud account."
                        )
                    }

                    Section("Riding") {
                        Toggle("Start music from the dash only with headphones", isOn: $model.requireHeadphones)
                        Text("Without them the dash says to connect headphones, and directions are not spoken.")
                            .font(.footnote).foregroundStyle(.secondary)
                        Toggle("Pause with the bike off, play again when it is back", isOn: $model.ignitionMusic)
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

                    Section("Developer") {
                        if navigation.hasKey {
                            Toggle("Simulate the drive", isOn: $navigation.simulateDrive)
                            Toggle("Pretend to be in Tokyo (for screenshots)", isOn: $navigation.elsewhere)
                        }
                        Toggle("Keep Spotify connected in background (experiment)", isOn: $model.keepSpotifyInBackground)
                        if demoRoute.running {
                            Button("Stop the demo route", action: demoRoute.stop)
                        } else {
                            Button("Play a demo route on the dash", action: demoRoute.start)
                        }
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

                    Section("Weather") {
                        Text("On the dash's Weather page: where you are, or where the route goes while one runs.")
                            .font(.footnote).foregroundStyle(.secondary)
                        // Open-Meteo's licence asks for this credit and link.
                        if let credit = URL(string: "https://open-meteo.com/") {
                            Link("Weather data by Open-Meteo.com", destination: credit)
                        }
                    }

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
                .listRowBackground(Theme.surface)
            }
            .scrollContentBackground(.hidden)
            .background(Theme.background)
            .navigationTitle("Settings")
            .toolbar { Button("Done") { dismiss() } }
        }
        .themed()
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
                    Text(line).font(.caption2.monospaced()).foregroundStyle(Theme.log(line))
                        .textSelection(.enabled)
                }
            }
            .padding(.horizontal)
        }
        .background(Theme.background)
        .scrollIndicators(.visible)
        .defaultScrollAnchor(.bottom)
        .navigationTitle("Log")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { ShareLink("Share all", item: log.text) }
    }
}



