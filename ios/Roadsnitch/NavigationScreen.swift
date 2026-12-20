import GoogleMaps
import GoogleNavigation
import MapKit
import SwiftUI

/// Navigation on one screen and one map, as a maps app has it: search for a
/// place, see the route to it, start, and ride, without changing page. The
/// dash shows the next turn; this is for the rider who takes the phone out
/// and wants the wider picture.
struct NavigationScreen: View {
    /// What the screen is doing, from the route's state.
    enum Phase {
        /// No route: searching, or looking at results.
        case search
        /// A route is drawn and waits for Start.
        case preview
        case guiding
    }

    @ObservedObject var navigation: GoogleNavigation
    @StateObject private var search = PlaceSearch()
    @Environment(\.dismiss) private var dismiss
    @State private var selected: String?
    /// The area the map shows while searching, or nil for the rider.
    @State private var area: MKMapRect?
    /// While guiding: the map shows the whole route, not the rider.
    @State private var overview = false
    @FocusState private var typing: Bool

    /// The least the map shows across, in metres, however close the pins.
    private static let leastSpan: CLLocationDistance = 3_000
    /// Clear map kept above a card, so the rider's arrow and Google's
    /// marks do not touch its edge.
    private static let cardGap: CGFloat = 24
    /// What the map shows across, in metres, around a picked place.
    private static let pickSpan: CLLocationDistance = 1_500
    /// Room left around the pins, as a share of what they span.
    private static let margin = 0.25
    /// The results card's share of the screen's height.
    private static let cardShare = 0.36
    private static let cornerRadius: CGFloat = 20
    /// Results offered under the search bar while typing.
    private static let dropdownRows = 5
    /// The route card's height above the bottom safe area, which the map
    /// keeps its own marks and the route clear of.
    private static let routeCard: CGFloat = 92
    /// The picked place's card, likewise.
    private static let placeCard: CGFloat = 150

    private var phase: Phase {
        navigation.destination == nil ? .search : navigation.guiding ? .guiding : .preview
    }

    /// What the dropdown offers: the results, or the recent places.
    private var listed: [PlaceSearch.Result] {
        search.query.isEmpty ? navigation.recents.map { .init(place: $0, detail: "") } : search.results
    }

    /// What the map and the card show: the results, or a picked recent place.
    private var pinned: [PlaceSearch.Result] {
        search.query.isEmpty ? listed.filter { $0.id == selected } : search.results
    }

    private var picked: PlaceSearch.Result? { listed.first { $0.id == selected } }

    var body: some View {
        GeometryReader { screen in
            let shown = phase == .search && !pinned.isEmpty && !typing
            let list = !shown ? 0 : picked == nil ? screen.size.height * Self.cardShare : Self.placeCard
            let card = phase == .search ? list : Self.routeCard
            ZStack(alignment: .bottom) {
                NavigationMap(
                    navigation: navigation, phase: phase,
                    // Google's terms keep other providers' places off its map.
                    pins: phase == .search && search.source == .google ? pinned : [],
                    selected: $selected, area: area,
                    // The cards run on down through the bottom safe area,
                    // and the map lies under that too.
                    covered: card > 0 ? card + screen.safeAreaInsets.bottom + Self.cardGap : 0,
                    overview: overview
                )
                // Under the bar too: stopping at it leaves a black band.
                .ignoresSafeArea()
                switch phase {
                case .search:
                    if card > 0 { results.frame(height: card) }
                case .preview: route.frame(height: card)
                case .guiding:
                    VStack(alignment: .trailing, spacing: 12) {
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
                        Text("Recent").font(.footnote).foregroundStyle(.secondary)
                            .padding(.horizontal, 16).padding(.top, 12)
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
                bar
                if phase == .search { shortcuts }
            }
        }
        .themed()
        .onAppear {
            navigation.requestLocation()
            search.near = navigation.lastLocation
            search.key = navigation.searchKey
            typing = phase == .search
        }
        .onDisappear(perform: navigation.restLocation)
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

    /// The whole width of the top. Searching: back, the text, and a button
    /// to clear it. With a route: back and where it goes.
    private var bar: some View {
        HStack(spacing: 12) {
            Button(action: back) {
                Image(systemName: "chevron.left").fontWeight(.semibold)
            }
            if let destination = navigation.destination {
                Text("To \(destination.name)").lineLimit(1)
                Spacer()
            } else {
                TextField("Where to?", text: $search.query)
                    .focused($typing)
                    .submitLabel(.search)
                    .autocorrectionDisabled()
                if !search.query.isEmpty {
                    Button {
                        search.query = ""
                        typing = true
                    } label: {
                        Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                    }
                }
            }
        }
        .foregroundStyle(.primary)
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .background(Theme.surface, in: Capsule())
        .shadow(radius: 4)
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    /// Back, one step: away from the keyboard, out of a preview to the
    /// search, or off the screen. A route being ridden keeps running.
    private func back() {
        if typing {
            typing = false
        } else if phase == .preview {
            navigation.stop()
        } else {
            dismiss()
        }
    }

    /// Placeholders the rider asked to see: the buttons do nothing yet, and
    /// no home or work place is stored anywhere.
    private var shortcuts: some View {
        HStack(spacing: 8) {
            ForEach([("Home", "house.fill"), ("Work", "briefcase.fill")], id: \.0) { title, icon in
                Button {
                } label: {
                    Label(title, systemImage: icon)
                        .font(.subheadline)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .background(Theme.surface, in: Capsule())
                }
                .foregroundStyle(.primary)
                .shadow(radius: 2)
            }
        }
        .padding(.horizontal, 12)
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
                    HStack(alignment: .top) {
                        Text(picked.place.name).font(.title3.weight(.bold)).lineLimit(1)
                        Spacer()
                        // Back to the other results.
                        Button {
                            selected = nil
                        } label: {
                            Image(systemName: "xmark.circle.fill").font(.title2).foregroundStyle(.secondary)
                        }
                    }
                    Text(picked.detail.isEmpty ? navigation.status : picked.detail)
                        .font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                    Spacer(minLength: 8)
                    HStack(spacing: 12) {
                        Button {
                            navigation.start(to: picked.place)
                        } label: {
                            Label("Directions", systemImage: "arrow.triangle.turn.up.right.diamond.fill")
                                .font(.headline)
                                .padding(.horizontal, 20)
                                .padding(.vertical, 12)
                                .background(Theme.blue, in: Capsule())
                        }
                        .foregroundStyle(Theme.background)
                        if !picked.detail.isEmpty, !navigation.status.isEmpty {
                            Text(navigation.status).font(.footnote).foregroundStyle(.secondary).lineLimit(2)
                        }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 16)
            } else {
                ScrollView { rows(pinned) }
            }
        }
    }

    /// With a route, as a maps app has it: the time left, large, with the
    /// distance and arrival time under it, and the action on the right:
    /// Start (or Cancel) for a preview, Exit while guiding.
    private var route: some View {
        card {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(navigation.remaining?.time ?? "Route ready")
                        .font(.title2.weight(.bold))
                        .foregroundStyle(Theme.green)
                    if let remaining = navigation.remaining {
                        Text(remaining.detail).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                Spacer()
                if phase == .preview {
                    Button("Cancel", action: navigation.stop).foregroundStyle(.secondary)
                    pill("Start", Theme.blue, action: navigation.go)
                } else {
                    pill("Exit", Theme.red, action: navigation.stop)
                }
            }
            .padding(.horizontal, 20)
            .frame(maxHeight: .infinity)
        }
    }

    private func pill(_ title: String, _ color: Color, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.headline)
                .padding(.horizontal, 22)
                .padding(.vertical, 12)
                .background(color, in: Capsule())
        }
        .foregroundStyle(Theme.background)
    }

    /// While guiding, down the right edge above the card: the whole route
    /// or back to the rider, and the voice on or off.
    private var controls: some View {
        VStack(spacing: 12) {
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
        }
        .shadow(radius: 3)
        .padding(.trailing, 12)
    }

    private func round(_ icon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.title3)
                .frame(width: 28, height: 28)
                .padding(12)
                .background(Theme.surface, in: Circle())
        }
        .foregroundStyle(.primary)
    }

    private func rows(_ results: [PlaceSearch.Result]) -> some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(results) { result in
                Button {
                    selected = result.id
                } label: {
                    HStack(spacing: 12) {
                        Image(systemName: "mappin.circle.fill").font(.title2).foregroundStyle(Theme.red)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(result.place.name).lineLimit(1)
                            if !result.detail.isEmpty {
                                Text(result.detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                            }
                        }
                        Spacer()
                        if selected == result.id {
                            Image(systemName: "checkmark").foregroundStyle(.tint)
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .contentShape(Rectangle())
                }
                .foregroundStyle(.primary)
                Divider().padding(.leading, 52)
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
    /// The area to show while searching, or nil for the rider.
    let area: MKMapRect?
    /// How much of the bottom the results card covers, in points.
    let covered: CGFloat
    /// While guiding: show the whole route, not the rider.
    let overview: Bool

    /// Street level, for the rider alone.
    private static let riderZoom: Float = 14

    final class Coordinator: NSObject, GMSMapViewDelegate {
        var parent: NavigationMap
        var markers: [GMSMarker] = []
        var pins: [PlaceSearch.Result] = []
        /// The map draws the navigation session's route.
        var routed = false
        var phase: NavigationScreen.Phase?
        var area: MKMapRect?
        var covered: CGFloat = -1
        var overview = false

        init(_ parent: NavigationMap) { self.parent = parent }

        func mapView(_ mapView: GMSMapView, didTap marker: GMSMarker) -> Bool {
            parent.selected = marker.userData as? String
            return true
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
        if state.pins != pins {
            state.pins = pins
            state.markers.forEach { $0.map = nil }
            state.markers = pins.map { pin in
                let marker = GMSMarker(position: pin.place.coordinate)
                marker.title = pin.place.name
                marker.userData = pin.id
                marker.map = map
                return marker
            }
        }
        if state.covered != covered {
            state.covered = covered
            map.padding = UIEdgeInsets(top: 0, left: 0, bottom: covered, right: 0)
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
