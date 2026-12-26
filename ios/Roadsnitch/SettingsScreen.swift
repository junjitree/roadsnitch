import SwiftUI
import UniformTypeIdentifiers

/// Everything set up at home rather than used on the bike. The first page
/// is a short list, one row for each thing there is to set up, and each
/// row opens a page of its own.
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

    private var version: String {
        let info = Bundle.main.infoDictionary
        return "Version \(info?["CFBundleShortVersionString"] as? String ?? "?") (build \(info?["CFBundleVersion"] as? String ?? "?"))"
    }

    var body: some View {
        NavigationStack {
            page("Settings") {
                Section {
                    row("Bike", "motorcycle.fill", dash.status) { bike }
                    row("Music", "music.note", spotify.status) { music }
                    row("Navigation", "map.fill", navigation.hasKey ? "Google key added" : "No Google key") {
                        navigationPage
                    }
                    row("Riding", "headphones", "Headphones, ignition, button sound") { riding }
                }
                Section {
                    row("About", "info.circle.fill", version) { about }
                    row("Developer", "hammer.fill", "Testing and the log") { developer }
                }
            }
            .toolbar { Button("Done") { dismiss() } }
        }
        .themed()
    }

    /// A page of settings, in the app's colours.
    private func page<Content: View>(_ title: String, @ViewBuilder _ content: () -> Content) -> some View {
        List { content().listRowBackground(Theme.surface) }
            .scrollContentBackground(.hidden)
            .background(Theme.background)
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
    }

    /// A row of the first page: what it sets up, how that stands, and the
    /// page it opens.
    private func row<Destination: View>(
        _ title: String, _ icon: String, _ detail: String, @ViewBuilder to destination: () -> Destination
    ) -> some View {
        NavigationLink {
            destination()
        } label: {
            Label {
                VStack(alignment: .leading) {
                    Text(title)
                    if !detail.isEmpty {
                        Text(detail).font(.footnote).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
            } icon: {
                Image(systemName: icon)
            }
        }
    }

    /// The ID this copy was signed with. SideStore and AltStore may change
    /// it when signing; Spotify and Google need the one actually used.
    private var bundleID: String { Bundle.main.bundleIdentifier ?? "?" }

    /// Numbered steps, a row each, for something set up on a website.
    private func steps(_ steps: [LocalizedStringKey]) -> some View {
        ForEach(steps.indices, id: \.self) { i in
            Label {
                Text(steps[i])
            } icon: {
                Text("\(i + 1)").foregroundStyle(Theme.blue)
            }
            .font(.subheadline)
        }
    }

    /// A value a website asks for, to copy rather than type.
    private func copied(_ title: String, _ value: String) -> some View {
        Button {
            UIPasteboard.general.string = value
        } label: {
            Label {
                VStack(alignment: .leading) {
                    Text("Copy the \(title)")
                    Text(value).font(.footnote).foregroundStyle(.secondary)
                }
            } icon: {
                Image(systemName: "doc.on.doc")
            }
        }
    }

    /// A website the steps are done on.
    @ViewBuilder
    private func website(_ title: String, _ address: String) -> some View {
        if let url = URL(string: address) {
            Link(destination: url) { Label(title, systemImage: "safari") }
        }
    }

    /// How to connect to the dash chosen, or to go back from it.
    private var pairingSteps: String {
        switch (dash.slot, dash.savedDash) {
        case (.simulator, _):
            "Start the simulator on the computer, scan, and pick the entry marked DASH."
        case (.bike, nil):
            """
            1. Turn the ignition on and stay next to the bike.
            2. On the dash, open General and choose "Reset Bluetooth pairing".
            3. While the dash says it is proceeding, tap "Scan for the dash" and pick HONDA BTU.
            4. Allow the pairing if iOS asks.

            The dash remembers one app at a time, so this replaces Honda's until you reset the pairing again.
            """
        case (.bike, _):
            "RoadSnitch connects by itself when the bike is on. To go back to Honda's app, forget the bike here "
                + "and reset the Bluetooth pairing on the dash."
        }
    }

    private var bike: some View {
        page("Bike") {
            Section {
                Text(dash.status)
            } footer: {
                if dash.slot == .simulator {
                    Text("Connecting to the simulator, not a motorcycle. Change it on the Developer page.")
                }
            }
            Section {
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
                    Button("Forget this \(dash.slot == .bike ? "bike" : "simulator") and its key",
                           role: .destructive, action: dash.forget)
                        .foregroundStyle(Theme.red)
                }
            } footer: {
                Text(pairingSteps)
            }
        }
    }

    private var music: some View {
        page("Music") {
            Section("Now playing") {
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
            }
            Section {
                Button("Connect Spotify", action: spotify.authorize)
                if spotify.playlistsAllowed {
                    Button("Refresh playlists (\(spotify.playlists.count) on the dash)", action: spotify.refreshPlaylists)
                }
            } header: {
                Text("Spotify")
            } footer: {
                Text(
                    spotify.playlistsAllowed
                        ? spotify.status
                        : "\(spotify.status)\nTap Connect Spotify once more to put your playlists on the dash.")
            }
            Section {
                TextField("Client ID", text: $spotify.ownClientID)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
            } header: {
                Text("Your Spotify app")
            } footer: {
                Text("\(spotify.clientIDNote)\nThe client ID of your own app in Spotify's developer dashboard.")
            }
            // Until Spotify is connected with all it is asked for.
            if !spotify.playlistsAllowed {
                Section {
                    steps([
                        "Open Spotify's developer dashboard, sign in and create an app.",
                        "Give it the redirect URI and the bundle ID below, and enable the **iOS** SDK.",
                        "Copy the app's **Client ID** into the field above.",
                        "Close RoadSnitch (swipe it away) and open it again.",
                        "Tap **Connect Spotify** above, and once more if it asks, for your playlists.",
                    ])
                    website("Open Spotify's dashboard", "https://developer.spotify.com/dashboard")
                    copied("redirect URI", SpotifyController.redirectURL.absoluteString)
                    copied("bundle ID", bundleID)
                } header: {
                    Text("How to set it up")
                } footer: {
                    Text(
                        "Needs Spotify Premium. For the handlebar to start Spotify while it is closed, delete Apple's "
                            + "Music app: iOS hands it the first press otherwise."
                    )
                }
            }
        }
    }

    private var navigationPage: some View {
        page("Navigation") {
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
                Section("Routes") {
                    Toggle("Motorcycle routes, where Google has them", isOn: $navigation.motorcycleRoutes)
                    Toggle("Show a coming turn over the dash's other pages", isOn: $model.turnPopups)
                    Stepper(value: $navigation.dailyLimit, in: GoogleNavigation.dailyLimitRange) {
                        Text("Destinations today: \(navigation.usedToday) of \(navigation.dailyLimit)")
                    }
                }
            }
            Section {
                if navigation.hasKey {
                    Button("Remove Google key", role: .destructive, action: navigation.forgetKey)
                        .foregroundStyle(Theme.red)
                } else {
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
            } header: {
                Text("Google key")
            } footer: {
                Text(
                    "Guidance by Google Maps, on your own API key. Google's terms forbid using it with a device built into a vehicle (Maps Platform Terms 3.2.3(f)); adding a key accepts that risk to your Google Cloud account."
                )
            }
            if !navigation.hasKey {
                Section {
                    steps([
                        "Open Google Cloud, sign in, make a project and switch its billing on.",
                        "Enable **Navigation SDK**, **Maps SDK for iOS** and **Places API (New)**.",
                        "Create an API key, restricted to iOS apps with the bundle ID below.",
                        "Paste the key into the field above and tap **Save key**.",
                    ])
                    website("Open Google Cloud", "https://console.cloud.google.com/")
                    copied("bundle ID", bundleID)
                } header: {
                    Text("How to get a key")
                } footer: {
                    Text(
                        "Google bills each destination past a free amount; a daily limit, shown here once there is a "
                            + "key, keeps the count down. Music and weather work without a key."
                    )
                }
            }
        }
    }

    private var riding: some View {
        page("Riding") {
            Section {
                Toggle("Start music from the dash only with headphones", isOn: $model.requireHeadphones)
            } footer: {
                Text("Without them the dash says to connect headphones, and directions are not spoken.")
            }
            Section {
                Toggle("Pause with the bike off, play again when it is back", isOn: $model.ignitionMusic)
            }
            Section {
                Toggle("Sound on handlebar presses", isOn: $sound.enabled)
                Button("Play it", action: sound.play)
                Button("Import a sound…") { importingSound = true }
                if sound.custom {
                    Button("Use the default click", action: sound.useDefault)
                }
            } header: {
                Text("Button sound")
            } footer: {
                Text("Its volume follows the ringer, not the music.")
            }
        }
        .fileImporter(isPresented: $importingSound, allowedContentTypes: [.audio]) { result in
            switch result {
            case .success(let url): sound.importSound(from: url)
            case .failure(let error): log.add("sound: import failed: \(error.localizedDescription)")
            }
        }
    }

    private var about: some View {
        page("About") {
            Section("Build") {
                Text(version)
                Text("Rust library \(String(cString: roadsnitch_version()))")
                Text("Bundle ID: \(bundleID)")
                    .textSelection(.enabled)
            }
            Section {
                // Open-Meteo's licence asks for this credit and link.
                if let credit = URL(string: "https://open-meteo.com/") {
                    Link("Weather data by Open-Meteo.com", destination: credit)
                }
            } header: {
                Text("Weather")
            } footer: {
                Text("On the dash's Weather page: where you are, or where the route goes while one runs.")
            }
        }
    }

    private var developer: some View {
        page("Developer") {
            Section {
                Picker("Connect to", selection: Binding(get: { dash.slot }, set: dash.use)) {
                    ForEach(DashLink.Slot.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.segmented)
            } header: {
                Text("Connect to")
            } footer: {
                Text("The simulator stands in for the dash on a Linux computer; the README says how to run it.")
            }
            Section {
                if navigation.hasKey {
                    Toggle("Simulate the drive", isOn: $navigation.simulateDrive)
                    Toggle("Pretend to be in Tokyo (for screenshots)", isOn: $navigation.elsewhere)
                }
                if demoRoute.running {
                    Button("Stop the demo route", action: demoRoute.stop)
                } else {
                    Button("Play a demo route on the dash", action: demoRoute.start)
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
