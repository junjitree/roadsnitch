import GoogleMaps
import GoogleNavigation
import MapKit
import SwiftUI

/// The app's main page: one map, as a maps app has it. Search for a place,
/// see the route to it, start, and ride, without changing page; the music
/// and the way to the settings lie over it. The dash shows the next turn;
/// this is for the rider who takes the phone out and wants the wider
/// picture.
struct NavigationScreen: View {
    /// What the screen is doing, from the route's state.
    enum Phase {
        /// No route: searching, or looking at results.
        case search
        /// A route is drawn and waits for Start.
        case preview
        case guiding
    }

    @ObservedObject var model: AppModel
    @ObservedObject var navigation: GoogleNavigation
    @ObservedObject var spotify: SpotifyController
    @ObservedObject var dash: DashLink
    @StateObject private var search = PlaceSearch()
    @State private var showingSettings = false
    @State private var showingFavorites = false
    /// The starred place whose star was tapped, until the rider confirms.
    @State private var unstarring: GoogleNavigation.Place?
    /// The music bar is opened out, with previous and next.
    @State private var musicOpen = false
    /// The shortcut the next picked place is saved under, if any.
    @State private var setting: GoogleNavigation.Shortcut?
    @State private var selected: String?
    /// The area the map shows while searching, or nil for the rider.
    @State private var area: MKMapRect?
    /// While guiding: the map shows the whole route, not the rider.
    @State private var overview = false
    @FocusState private var typing: Bool

    /// The least the map shows across, in metres, however close the pins.
    private static let leastSpan: CLLocationDistance = 3_000
    /// Clear map kept above a card, so Google's marks do not touch its
    /// edge.
    private static let cardGap: CGFloat = 4
    /// What the map shows across, in metres, around a picked place.
    private static let pickSpan: CLLocationDistance = 1_500
    /// Room left around the pins, as a share of what they span.
    private static let margin = 0.25
    /// The results card's share of the screen's height.
    private static let cardShare: CGFloat = 0.36
    private static let cornerRadius: CGFloat = 20
    /// Results offered under the search bar while typing.
    private static let dropdownRows = 4
    /// Recent places offered before anything is typed.
    private static let recentRows = 2
    /// The app is used on the bike, in riding gloves, at a stop: with the
    /// phone in a mount or pulled from a jacket. Everything tapped is at
    /// least this tall and wide, and kept this far from its neighbour.
    private static let target: CGFloat = 64
    private static let gap: CGFloat = 16
    /// The cards' heights above the bottom safe area, which the map keeps
    /// its own marks and the route clear of: the picked place, the route
    /// before the start, and the route while guiding.
    private static let placeCard: CGFloat = 196
    private static let previewCard: CGFloat = 184
    private static let guidingCard: CGFloat = 96
    /// The music bar, and the room under it.
    private static let musicBar: CGFloat = 80
    private static let artSide: CGFloat = 56
    /// Opened out: the cover, and the middle button of the three.
    private static let openArtSide: CGFloat = 96
    private static let playSide: CGFloat = 88
    private static let edge: CGFloat = 12

    private var phase: Phase {
        navigation.destination == nil ? .search : navigation.guiding ? .guiding : .preview
    }

    /// What the dropdown offers: the results, or the recent places.
    private var listed: [PlaceSearch.Result] {
        if navigation.elsewhere && search.query.isEmpty { return [] }
        return search.query.isEmpty
            ? navigation.recents.prefix(Self.recentRows).map { .init(place: $0, detail: "") } : search.results
    }

    /// What the map and the card show: the results, or a picked recent place.
    private var pinned: [PlaceSearch.Result] {
        search.query.isEmpty ? listed.filter { $0.id == selected } : search.results
    }

    private var picked: PlaceSearch.Result? { listed.first { $0.id == selected } }

    var body: some View {
        Group {
            // Google's map cannot be made before its key is given.
            if navigation.searchKey == nil { setup } else { page }
        }
        .sheet(isPresented: $showingSettings) {
            SettingsScreen(
                model: model, spotify: spotify, dash: dash, sound: model.sound, demoRoute: model.demoRoute,
                navigation: navigation, log: model.log, setting: $setting)
        }
        .removesFavorite($unstarring, from: navigation)
        .sheet(isPresented: $showingFavorites) {
            FavoritesSheet(navigation: navigation) { place in
                typing = false
                navigation.start(to: place)
            }
        }
        .themed()
    }

    /// The page without a map, for a rider who has given no Google key:
    /// the bike and the music are all of the app then, so this is a music
    /// page with the bike's state, not a request for a key. The key is
    /// offered once, small, under it.
    private var setup: some View {
        VStack(spacing: Self.gap) {
            HStack(spacing: Self.gap) {
                Image(systemName: "motorcycle.fill")
                    .font(.title)
                    .foregroundStyle(dash.ready ? Theme.green : Theme.red)
                VStack(alignment: .leading, spacing: 2) {
                    Text("RoadSnitch").font(.title2.weight(.bold))
                    Text(dash.ready ? "Bike connected" : "Bike not connected")
                        .font(.subheadline).foregroundStyle(.secondary)
                }
                Spacer()
                round("gearshape.fill") { showingSettings = true }
            }
            .padding(.horizontal, Self.edge)
            Spacer()
            if hasMusic {
                player(open: true)
            } else {
                Text("Nothing is playing. Start something in Spotify and it shows here and on the dash.")
                    .multilineTextAlignment(.center).foregroundStyle(.secondary)
                    .padding(.horizontal, Self.edge)
            }
            Spacer()
            Text("For the map and navigation, add a Google Maps key in the settings.")
                .font(.footnote).multilineTextAlignment(.center).foregroundStyle(.secondary)
                .padding(.horizontal, Self.edge)
        }
        .padding(.vertical, Self.gap)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.background)
    }

    private var hasMusic: Bool { !spotify.title.isEmpty }

    /// What lies over the map, for it to keep its own marks and the camera
    /// clear of: the bars at the top, and at the bottom a card or the music
    /// bar. Where the map runs into the bottom safe area, that too; while
    /// guiding it ends behind the card's top edge instead.
    private func covered(card: CGFloat, player: Bool, safe: EdgeInsets) -> UIEdgeInsets {
        let top = safe.top + Self.cardGap
        if phase == .guiding {
            return UIEdgeInsets(top: top, left: 0, bottom: Self.cornerRadius + Self.cardGap, right: 0)
        }
        var bottom = safe.bottom
        if card > 0 {
            bottom += card + Self.cardGap
        } else if player {
            bottom += Self.musicBar + Self.edge + Self.cardGap
        }
        return UIEdgeInsets(top: top, left: 0, bottom: bottom, right: 0)
    }

    /// The height of the card at the bottom, above the safe area: none
    /// while typing or with nothing to list.
    private func cardHeight(in height: CGFloat) -> CGFloat {
        switch phase {
        case .preview: return Self.previewCard
        case .guiding: return Self.guidingCard
        case .search:
            if pinned.isEmpty || typing { return 0 }
            return picked == nil ? height * Self.cardShare : Self.placeCard
        }
    }

    /// The map, under everything else on the page.
    private func map(card: CGFloat, covered: UIEdgeInsets) -> some View {
        let guiding = phase == .guiding
        // Google's terms keep other providers' places off its map.
        let pins: [PlaceSearch.Result] = phase == .search && search.source == .google ? pinned : []
        // While guiding the map ends just behind the card's top edge: lying
        // under the card and told to keep clear of it, Google's following
        // camera still put the rider's arrow behind it (seen on the phone
        // twice, 2026-12-20).
        let lift: CGFloat = guiding ? card - Self.cornerRadius : 0
        // Under the top bar too: stopping at it leaves a black band.
        let edges: Edge.Set = guiding ? [.top, .horizontal] : .all
        return NavigationMap(
            navigation: navigation, phase: phase, pins: pins, selected: $selected, onTap: closeMusic, area: area,
            covered: covered, overview: overview
        )
        .padding(.bottom, lift)
        .ignoresSafeArea(edges: edges)
    }

    /// A tap on the map closes the opened music card.
    private func closeMusic() {
        withAnimation { musicOpen = false }
    }

    private var page: some View {
        GeometryReader { screen in
            let card: CGFloat = cardHeight(in: screen.size.height)
            // The music bar has the bottom while nothing else needs it.
            let player: Bool = phase == .search && card == 0 && !typing && hasMusic
            ZStack(alignment: .bottom) {
                map(card: card, covered: covered(card: card, player: player, safe: screen.safeAreaInsets))
                switch phase {
                case .search:
                    if card > 0 { results.frame(height: card) } else if player { music.padding(.bottom, Self.edge) }
                case .preview: route.frame(height: card)
                case .guiding:
                    VStack(alignment: .trailing, spacing: Self.gap) {
                        controls
                        route.frame(height: card)
                    }
                }
            }
        }
        .overlay(alignment: .top) {
            if phase == .search, typing, !listed.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    if search.query.isEmpty {
                        Text("Recent").font(.subheadline).foregroundStyle(.secondary)
                            .padding(.horizontal, 20).padding(.top, 12)
                    }
                    rows(Array(listed.prefix(Self.dropdownRows)))
                }
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: Self.cornerRadius))
                .shadow(radius: 4)
                .padding(.horizontal, 12)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 8) {
                    bar
                    if phase == .search, !typing {
                        round("gearshape.fill") { showingSettings = true }
                            .shadow(radius: 4)
                            .accessibilityLabel("Settings")
                    }
                }
                .padding(.horizontal, Self.edge)
                .padding(.vertical, 8)
                if phase == .search {
                    if let setting { banner(setting) } else { shortcuts }
                    if !typing, picked == nil, !navigation.status.isEmpty { notice }
                }
            }
        }
        .onAppear {
            navigation.requestLocation()
            search.near = navigation.lastLocation
            search.key = navigation.searchKey
        }
        // A shortcut is to be set, from here or from the settings: search.
        // Typing again: what the last route said is old news.
        .onChange(of: typing) { _, typing in
            guard typing else { return }
            // The app stays alive for days: where the rider is now, and
            // Google's search again if it was given up on earlier.
            search.begin(near: navigation.lastLocation)
            navigation.clearStatus()
            musicOpen = false
        }
        .onChange(of: setting) { _, setting in
            guard setting != nil else { return }
            selected = nil
            typing = true
        }
        // Each ride starts following the rider.
        .onChange(of: navigation.guiding) { _, _ in overview = false }
        // New results: show them all. A pick: move in on it.
        .onChange(of: search.results) { _, results in
            selected = nil
            frame(results.map(\.place.coordinate))
        }
        .onChange(of: selected) { _, _ in
            guard let picked else {
                // The pick was closed: back to all the results.
                frame(pinned.map(\.place.coordinate))
                return
            }
            typing = false
            // Its neighbourhood, not the whole way from the rider: the
            // route's preview shows that.
            let centre = MKMapPoint(picked.place.coordinate)
            let span = Self.pickSpan * MKMapPointsPerMeterAtLatitude(picked.place.coordinate.latitude)
            area = MKMapRect(x: centre.x - span / 2, y: centre.y - span / 2, width: span, height: span)
        }
    }

    // MARK: The top

    /// The search bar. Searching: the text and a button to clear it. With a
    /// route: where it goes. Its first button starts a search, puts the
    /// keyboard away, or leaves a previewed route, whichever applies.
    private var bar: some View {
        HStack(spacing: 0) {
            let leaves = typing || phase == .preview
            Button {
                if typing {
                    typing = false
                } else if phase == .preview {
                    navigation.stop()
                } else if phase == .search {
                    typing = true
                }
            } label: {
                Image(systemName: leaves ? "chevron.left" : phase == .search ? "magnifyingglass" : "location.north.fill")
                    .font(.title2.weight(.semibold))
                    .frame(width: Self.target, height: Self.target)
                    .contentShape(Rectangle())
            }
            if let destination = navigation.destination {
                Text("To \(destination.name)").font(.title3.weight(.semibold)).lineLimit(1)
                Spacer()
            } else {
                TextField("Where to?", text: $search.query)
                    .font(.title3)
                    .focused($typing)
                    .submitLabel(.search)
                    .autocorrectionDisabled()
                    .frame(height: Self.target)
                if !search.query.isEmpty {
                    Button {
                        search.query = ""
                        typing = true
                    } label: {
                        Image(systemName: "xmark.circle.fill").font(.title2).foregroundStyle(.secondary)
                            .frame(width: Self.target, height: Self.target)
                            .contentShape(Rectangle())
                    }
                }
            }
            // The bike: green while it is connected, red while not.
            Image(systemName: "motorcycle.fill")
                .font(.title3)
                .foregroundStyle(dash.ready ? Theme.green : Theme.red)
                .accessibilityLabel(dash.ready ? "Bike connected" : "Bike not connected")
        }
        .foregroundStyle(.primary)
        .padding(.trailing, 16)
        .background(Theme.surface, in: Capsule())
        .shadow(radius: 4)
    }

    /// Home and Work: straight to the route when set, else to setting it.
    /// Beside them, the way to the starred places.
    private var shortcuts: some View {
        HStack(spacing: Self.gap) {
            ForEach(GoogleNavigation.Shortcut.allCases) { shortcut in
                let place = navigation.shortcuts[shortcut.rawValue]
                Button {
                    if let place {
                        typing = false
                        navigation.start(to: place)
                    } else {
                        setting = shortcut
                    }
                } label: {
                    Label(place == nil ? "Set \(shortcut.title)" : shortcut.title, systemImage: shortcut.icon)
                        .font(.headline)
                        .frame(maxWidth: .infinity, minHeight: Self.target)
                        .background(Theme.surface, in: Capsule())
                }
                .foregroundStyle(.primary)
                .shadow(radius: 2)
            }
            Button {
                typing = false
                showingFavorites = true
            } label: {
                Image(systemName: "star.fill").font(.title3)
                    .frame(width: Self.target, height: Self.target)
                    .background(Theme.surface, in: Circle())
            }
            .foregroundStyle(Theme.yellow)
            .shadow(radius: 2)
            .accessibilityLabel("Favorites")
        }
        .padding(.horizontal, Self.edge)
        .padding(.bottom, 8)
    }

    /// In place of the shortcuts while one is being set.
    private func banner(_ shortcut: GoogleNavigation.Shortcut) -> some View {
        HStack {
            Label("Pick your \(shortcut.title.lowercased())", systemImage: shortcut.icon).font(.headline)
            Spacer()
            Button {
                setting = nil
            } label: {
                Image(systemName: "xmark").font(.title3.weight(.bold))
                    .frame(width: Self.target, height: Self.target)
                    .contentShape(Rectangle())
            }
            .foregroundStyle(Theme.red)
            .accessibilityLabel("Cancel")
        }
        .padding(.leading, 20)
        .background(Theme.surface, in: Capsule())
        .shadow(radius: 2)
        .padding(.horizontal, Self.edge)
        .padding(.bottom, 8)
    }

    /// A wait or a problem with the route just asked for, under the
    /// shortcuts; nothing while all is well.
    private var notice: some View {
        Text(navigation.status)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(navigation.finding ? Theme.text : Theme.red)
            .lineLimit(2)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .background(Theme.surface, in: Capsule())
            .shadow(radius: 2)
            .padding(.horizontal, Self.edge)
            .padding(.bottom, 8)
    }

    // MARK: The bottom

    private func card<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        content()
            .background(
                Theme.surface
                    .clipShape(
                        UnevenRoundedRectangle(
                            topLeadingRadius: Self.cornerRadius, topTrailingRadius: Self.cornerRadius)
                    )
                    .shadow(radius: 8)
                    .ignoresSafeArea(edges: .bottom))
    }

    /// Searching: the picked place with the way to route to it, or the
    /// results to pick from.
    private var results: some View {
        card {
            if let picked {
                VStack(alignment: .leading, spacing: 4) {
                    Text(picked.place.name).font(.title2.weight(.bold)).lineLimit(1)
                    Text(picked.detail).font(.body).foregroundStyle(.secondary).lineLimit(1)
                    Text(navigation.status).font(.subheadline)
                        .foregroundStyle(navigation.finding ? Theme.text : Theme.red).lineLimit(1)
                    Spacer(minLength: 0)
                    HStack(spacing: Self.gap) {
                        // Back to the other results.
                        leave("xmark", "Close") { selected = nil }
                        if let setting {
                            main("Set as \(setting.title)", setting.icon) {
                                navigation.save(picked.place, as: setting)
                                self.setting = nil
                                selected = nil
                                search.query = ""
                            }
                        } else {
                            star(picked.place)
                            main("Directions", "arrow.triangle.turn.up.right.diamond.fill") {
                                navigation.start(to: picked.place)
                            }
                        }
                    }
                }
                .padding(Self.gap)
            } else {
                ScrollView { rows(pinned) }
            }
        }
    }

    /// With a route: the time left, large, with the distance and arrival
    /// time. Before the start it sits over Cancel and Start; while guiding,
    /// beside Exit.
    private var route: some View {
        card {
            if phase == .preview {
                VStack(alignment: .leading, spacing: 0) {
                    remaining
                    Spacer(minLength: 0)
                    HStack(spacing: Self.gap) {
                        leave("xmark", "Cancel", action: navigation.stop)
                        main("Start", "location.north.fill", action: navigation.go)
                    }
                }
                .padding(Self.gap)
            } else {
                HStack(spacing: Self.gap) {
                    Button(action: navigation.stop) {
                        Label("Exit", systemImage: "xmark")
                            .font(.title3.weight(.bold))
                            .padding(.horizontal, 20)
                            .frame(height: Self.target)
                            .background(Theme.red, in: Capsule())
                    }
                    .foregroundStyle(Theme.background)
                    remaining
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, Self.gap)
                .frame(maxHeight: .infinity)
            }
        }
    }

    private var remaining: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(navigation.remaining?.time ?? "Route ready")
                .font(.title.weight(.bold))
                .foregroundStyle(Theme.green)
            if let remaining = navigation.remaining {
                Text(remaining.detail).font(.title3).foregroundStyle(.secondary).lineLimit(1)
            }
        }
    }

    /// A card's main action: a bar across what is left of its width.
    private func main(_ title: String, _ icon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: icon)
                .font(.title3.weight(.bold))
                .frame(maxWidth: .infinity, minHeight: Self.target)
                .background(Theme.blue, in: Capsule())
        }
        .foregroundStyle(Theme.background)
    }

    /// The way out of a card, at its left and apart from the main action.
    private func leave(_ icon: String, _ name: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.title2.weight(.bold))
                .frame(width: Self.target, height: Self.target)
                .background(Theme.background, in: Circle())
        }
        .foregroundStyle(Theme.red)
        .accessibilityLabel(name)
    }

    /// Stars the place, or asks to take its star away; filled while it has
    /// one.
    private func star(_ place: GoogleNavigation.Place) -> some View {
        let starred = navigation.favorites.contains(place)
        return Button {
            // Taking a star away asks first.
            if starred { unstarring = place } else { navigation.toggleFavorite(place) }
        } label: {
            Image(systemName: starred ? "star.fill" : "star")
                .font(.title2.weight(.bold))
                .frame(width: Self.target, height: Self.target)
                .background(Theme.background, in: Circle())
        }
        .foregroundStyle(Theme.yellow)
        .accessibilityLabel(starred ? "Remove from favorites" : "Add to favorites")
    }

    /// While guiding, down the right edge above the card: the whole route
    /// or back to the rider, and the voice on or off.
    private var controls: some View {
        VStack(spacing: Self.gap) {
            // One button both ways, in place of Google's own re-centre.
            round(overview ? "location.north.fill" : "point.topleft.down.to.point.bottomright.curvepath") {
                overview.toggle()
            }
            .accessibilityLabel(overview ? "Follow me" : "Route overview")
            round(navigation.muted ? "speaker.slash.fill" : "speaker.wave.2.fill") {
                navigation.muted.toggle()
            }
            .foregroundStyle(navigation.muted ? Theme.red : Theme.text)
            .accessibilityLabel(navigation.muted ? "Turn the voice on" : "Turn the voice off")
            // The music bar, shrunk: the track's name is on the dash.
            if hasMusic {
                Button(action: spotify.togglePlayPause) {
                    Image(systemName: "playpause.fill")
                        .font(.title2)
                        .frame(width: Self.target, height: Self.target)
                        .background {
                            // The cover, darkened so the symbol reads on it.
                            if let art = spotify.art {
                                Image(uiImage: art).resizable().scaledToFill().overlay(Color.black.opacity(0.45))
                            } else {
                                Theme.surface
                            }
                        }
                        .clipShape(Circle())
                }
                .foregroundStyle(spotify.art == nil ? Theme.text : .white)
                .accessibilityLabel("Play or pause")
            }
        }
        .shadow(radius: 3)
        .padding(.trailing, Self.gap)
    }

    private func round(_ icon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.title2)
                .frame(width: Self.target, height: Self.target)
                .background(Theme.surface, in: Circle())
        }
        .foregroundStyle(.primary)
    }

    /// What is playing. Closed: the cover, the track and play/pause. A tap
    /// on it, away from that button, opens it out: a larger cover, the
    /// playlist, and previous, play/pause and next in a row. A tap on its
    /// upper part, or on the map, closes it again. One symbol serves play
    /// and pause: one that follows the state lags behind the music while
    /// the state comes back.
    private var music: some View { player(open: musicOpen) }

    /// The music bar, or opened out into its card: the page without a map
    /// shows it open always.
    private func player(open: Bool) -> some View {
        VStack(spacing: Self.gap) {
            HStack(spacing: 14) {
                let side = open ? Self.openArtSide : Self.artSide
                if let art = spotify.art {
                    // Round in the closed bar, to sit in the pill's round
                    // end; a cover with corners in the opened card.
                    Image(uiImage: art).resizable().scaledToFill()
                        .frame(width: side, height: side)
                        .clipShape(RoundedRectangle(cornerRadius: open ? 8 : side / 2))
                } else {
                    Image(systemName: "music.note").font(.title2).foregroundStyle(Theme.green)
                        .frame(width: side, height: side)
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(spotify.title).font(open ? .title3.weight(.semibold) : .headline)
                        .lineLimit(open ? 2 : 1)
                    Text(spotify.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                    if open, let playlist = spotify.playlistName {
                        Text(playlist).font(.subheadline).foregroundStyle(Theme.green).lineLimit(1)
                    }
                }
                Spacer(minLength: 0)
                if !open { transport("playpause.fill", "Play or pause", Self.target, spotify.togglePlayPause) }
            }
            .frame(minHeight: Self.target)
            .contentShape(Rectangle())
            .onTapGesture { withAnimation { musicOpen.toggle() } }
            if open {
                HStack {
                    Spacer()
                    transport("backward.fill", "Previous", Self.target + 8, spotify.previous)
                    Spacer()
                    transport("playpause.fill", "Play or pause", Self.playSide, spotify.togglePlayPause)
                    Spacer()
                    transport("forward.fill", "Next", Self.target + 8, spotify.next)
                    Spacer()
                }
            }
        }
        .foregroundStyle(.primary)
        .padding(.leading, 12)
        .padding(.trailing, 8)
        .padding(.vertical, (Self.musicBar - Self.target) / 2)
        // Closed it is a bar to press, so a pill like the others; opened
        // out it holds controls, so a card.
        .background(
            Theme.surface,
            in: RoundedRectangle(cornerRadius: open ? Self.cornerRadius : Self.musicBar / 2))
        .shadow(radius: 4)
        .padding(.horizontal, Self.edge)
    }

    private func transport(_ icon: String, _ name: String, _ side: CGFloat, _ action: @escaping () -> Void)
        -> some View
    {
        Button(action: action) {
            Image(systemName: icon)
                .font(side > Self.target + 8 ? .title : .title2)
                .frame(width: side, height: side)
                .background(Theme.background, in: Circle())
        }
        .accessibilityLabel(name)
    }

    private func rows(_ results: [PlaceSearch.Result]) -> some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(results) { result in
                Button {
                    selected = result.id
                } label: {
                    HStack(spacing: 14) {
                        Image(systemName: "mappin.circle.fill").font(.title).foregroundStyle(Theme.red)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(result.place.name).font(.title3).lineLimit(1)
                            if !result.detail.isEmpty {
                                Text(result.detail).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                            }
                        }
                        Spacer()
                    }
                    .padding(.horizontal, 20)
                    .frame(minHeight: Self.target + 8)
                    .contentShape(Rectangle())
                }
                .foregroundStyle(.primary)
                Divider().padding(.leading, 68)
            }
            if !search.error.isEmpty {
                Text(search.error).font(.footnote).foregroundStyle(.secondary).padding(16)
            }
            if !search.note.isEmpty {
                Text(search.note).font(.footnote).foregroundStyle(Theme.yellow).padding(16)
            }
        }
    }

    /// Sets the area the map shows while searching: these places together
    /// with the rider, with a margin, and never closer than `leastSpan`;
    /// with no places, the rider alone.
    private func frame(_ places: [CLLocationCoordinate2D]) {
        let points = (places + [navigation.lastLocation].compactMap { $0 }).map(MKMapPoint.init)
        guard !places.isEmpty, let first = points.first else {
            area = nil
            return
        }
        let rect = points.dropFirst().reduce(MKMapRect(origin: first, size: .init())) {
            $0.union(MKMapRect(origin: $1, size: .init()))
        }
        let least = Self.leastSpan * MKMapPointsPerMeterAtLatitude(rect.origin.coordinate.latitude)
        let width = max(rect.width * (1 + 2 * Self.margin), least)
        let height = max(rect.height * (1 + 2 * Self.margin), least)
        area = rect.insetBy(dx: (rect.width - width) / 2, dy: (rect.height - height) / 2)
    }
}

/// The screen's one Google map: search pins, then the route.
private struct NavigationMap: UIViewRepresentable {
    let navigation: GoogleNavigation
    let phase: NavigationScreen.Phase
    let pins: [PlaceSearch.Result]
    @Binding var selected: String?
    /// The map itself was tapped, not a pin.
    let onTap: () -> Void
    /// The area to show while searching, or nil for the rider.
    let area: MKMapRect?
    /// How far in from each edge the screen's bars and cards cover the map.
    let covered: UIEdgeInsets
    /// While guiding: show the whole route, not the rider.
    let overview: Bool

    /// Street level, for the rider alone.
    private static let riderZoom: Float = 14

    /// The name under a pin: its text, the widest it gets before it is cut
    /// short, and the space around the text.
    private static let pinFont = UIFont.systemFont(ofSize: 15, weight: .semibold)
    private static let pinNameWidth: CGFloat = 150
    private static let pinNamePadding = CGSize(width: 8, height: 3)
    private static let pinNameCorner: CGFloat = 6

    /// Google's pin with the place's name under it, so that the results
    /// can be told apart on the map without tapping each. Returns the
    /// view and where in it the pin's tip is, for the marker's anchor.
    /// Names of results close together overlap: nothing spaces them out.
    private static func pin(named name: String) -> (UIView, CGPoint) {
        let image = UIImageView(image: GMSMarker.markerImage(with: nil))
        let label = UILabel()
        label.text = name
        label.font = pinFont
        label.textColor = UIColor(Theme.text)
        label.backgroundColor = UIColor(Theme.surface)
        label.textAlignment = .center
        label.lineBreakMode = .byTruncatingTail
        label.layer.cornerRadius = pinNameCorner
        label.layer.masksToBounds = true
        let text = label.sizeThatFits(CGSize(width: pinNameWidth, height: .greatestFiniteMagnitude))
        let name = CGSize(
            width: min(text.width, pinNameWidth) + 2 * pinNamePadding.width,
            height: text.height + 2 * pinNamePadding.height)
        let pin = image.frame.size
        let whole = CGSize(width: max(name.width, pin.width), height: pin.height + name.height)
        image.frame.origin = CGPoint(x: (whole.width - pin.width) / 2, y: 0)
        label.frame = CGRect(
            x: (whole.width - name.width) / 2, y: pin.height, width: name.width, height: name.height)
        let view = UIView(frame: CGRect(origin: .zero, size: whole))
        view.addSubview(image)
        view.addSubview(label)
        return (view, CGPoint(x: 0.5, y: pin.height / whole.height))
    }

    final class Coordinator: NSObject, GMSMapViewDelegate {
        var parent: NavigationMap
        var markers: [GMSMarker] = []
        var pins: [PlaceSearch.Result] = []
        /// The map draws the navigation session's route.
        var routed = false
        var phase: NavigationScreen.Phase?
        var area: MKMapRect?
        var covered: UIEdgeInsets?
        var overview = false

        init(_ parent: NavigationMap) { self.parent = parent }

        func mapView(_ mapView: GMSMapView, didTap marker: GMSMarker) -> Bool {
            parent.selected = marker.userData as? String
            return true
        }

        func mapView(_ mapView: GMSMapView, didTapAt coordinate: CLLocationCoordinate2D) {
            parent.onTap()
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> GMSMapView {
        // Screen-sized and with a camera from the start: a map made with
        // neither stayed blank until touched (seen on the phone, 2026-12-20).
        let options = GMSMapViewOptions()
        options.frame = UIScreen.main.bounds
        if let rider = navigation.lastLocation {
            options.camera = GMSCameraPosition(target: rider, zoom: Self.riderZoom)
        }
        let map = GMSMapView(options: options)
        map.isMyLocationEnabled = true
        // The screen names everything that covers the map, the safe areas
        // included. Left to add those itself, the map knew nothing of the
        // bars the screen lays over its top, and its compass sat against
        // them (seen on the phone, 2026-12-20).
        map.paddingAdjustmentBehavior = .never
        map.delegate = context.coordinator
        return map
    }

    func updateUIView(_ map: GMSMapView, context: Context) {
        let state = context.coordinator
        state.parent = self
        // The session exists from the first route on. Google advises this
        // before any other navigation call on the map.
        if !state.routed, phase != .search, navigation.show(on: map) {
            state.routed = true
            map.settings.isNavigationHeaderEnabled = false
            // The screen's own button switches between the route and the
            // rider, so Google's re-centre button would be a second one.
            map.settings.isRecenterButtonEnabled = false
            // The screen draws its own card of time, distance and arrival.
            map.settings.isNavigationFooterEnabled = false
            map.settings.compassButton = true
            map.isTrafficEnabled = true
            // Night colours at any hour: the app is dark, and so is the
            // map before a route, which the rider preferred.
            map.lightingMode = .lowLight
        }
        // The map's own dot is the phone's real position until a route is
        // on it, so it is hidden while the app pretends to be elsewhere.
        map.isMyLocationEnabled = !(navigation.elsewhere && phase == .search)
        if state.pins != pins {
            state.pins = pins
            state.markers.forEach { $0.map = nil }
            state.markers = pins.map { pin in
                let marker = GMSMarker(position: pin.place.coordinate)
                marker.title = pin.place.name
                let (view, tip) = Self.pin(named: pin.place.name)
                marker.iconView = view
                marker.groundAnchor = tip
                // The view never changes: drawn once, not every frame.
                marker.tracksViewChanges = false
                marker.userData = pin.id
                marker.map = map
                return marker
            }
        }
        if state.covered != covered {
            state.covered = covered
            map.padding = covered
        }
        let sameArea: Bool
        switch (state.area, area) {
        case (nil, nil): sameArea = true
        case let (old?, new?): sameArea = MKMapRectEqualToRect(old, new)
        default: sameArea = false
        }
        guard phase != state.phase || !sameArea || overview != state.overview else { return }
        state.phase = phase
        state.area = area
        state.overview = overview
        switch phase {
        case .search:
            if state.routed { map.cameraMode = .free }
            if let area {
                let corner = MKMapPoint(x: area.maxX, y: area.maxY).coordinate
                let bounds = GMSCoordinateBounds(coordinate: area.origin.coordinate, coordinate: corner)
                map.animate(with: GMSCameraUpdate.fit(bounds, withPadding: 0))
            } else if let rider = navigation.lastLocation {
                map.animate(to: GMSCameraPosition(target: rider, zoom: Self.riderZoom))
            }
        case .preview:
            if state.routed { map.cameraMode = .overview }
        case .guiding:
            if state.routed { map.cameraMode = overview ? .overview : .following }
        }
    }
}
