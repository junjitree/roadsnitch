import MapKit
import SwiftUI

/// Place search. With the rider's Google key it asks Google's Places API
/// (Text Search), whose places match the Google map and the route; that is
/// billed per request beyond a monthly free amount, so requests are counted
/// against a daily limit. Without a key, past the limit, or when Google
/// refuses (the API not enabled on the key), it asks Apple's MapKit, which
/// is free. Results follow the typed text, each with its position.
@MainActor
final class PlaceSearch: ObservableObject {
    struct Result: Identifiable, Hashable {
        let place: GoogleNavigation.Place
        /// The address, to tell places of one name apart.
        let detail: String
        var id: String { place.id }
    }

    /// Whose places the results are. Google's terms keep its places on its
    /// own map, so the screen draws the map to match.
    enum Source {
        case google, apple
    }

    /// How long typing must pause before a search is sent.
    private static let pause: Duration = .milliseconds(400)
    /// How far around the rider results are preferred, in metres; the most
    /// Google's `locationBias` circle accepts.
    private static let reach: CLLocationDistance = 50_000
    /// Google searches allowed a day. Google's price list gave Text Search
    /// 5,000 free a month when this was written (2026-12-20); this stays
    /// under that over a 31-day month.
    static let dailyLimit = 150
    private static let endpoint = URL(string: "https://places.googleapis.com/v1/places:searchText")
    private static let fields = "places.displayName,places.formattedAddress,places.location"

    @Published var query = "" {
        didSet { search() }
    }
    @Published private(set) var results: [Result] = []
    @Published private(set) var error = ""
    @Published private(set) var source = Source.apple
    /// Why Apple's search is in use although a key is set, if it is.
    @Published private(set) var note = ""
    /// Where to prefer results, if known.
    var near: CLLocationCoordinate2D?
    /// The rider's Google key, if there is one.
    var key: String? {
        didSet { source = key == nil ? .apple : .google }
    }
    private var running: Task<Void, Never>?

    private func search() {
        running?.cancel()
        let text = query.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else {
            results = []
            error = ""
            return
        }
        running = Task {
            try? await Task.sleep(for: Self.pause)
            guard !Task.isCancelled else { return }
            do {
                var found: [Result]?
                if source == .google, let key { found = try await google(text, key: key) }
                let places: [Result]
                if let found { places = found } else { places = try await apple(text) }
                guard !Task.isCancelled else { return }
                results = places
                error = places.isEmpty ? "Nothing found" : ""
            } catch {
                guard !Task.isCancelled else { return }
                results = []
                self.error = "Search failed: \(error.localizedDescription)"
            }
        }
    }

    /// Google's places for the text, or nil, with Apple's search taking
    /// over, when today's limit is used up or Google refuses the request.
    private func google(_ text: String, key: String) async throws -> [Result]? {
        guard let endpoint = Self.endpoint else { return nil }
        guard countToday() <= Self.dailyLimit else {
            fallBack("Today's \(Self.dailyLimit) Google searches are used; using Apple's")
            return nil
        }
        struct Coordinate: Codable {
            let latitude: Double
            let longitude: Double
        }
        struct Circle: Encodable {
            let center: Coordinate
            let radius: Double
        }
        struct Bias: Encodable {
            let circle: Circle
        }
        struct Query: Encodable {
            let textQuery: String
            let locationBias: Bias?
        }
        struct Answer: Decodable {
            struct Name: Decodable {
                let text: String
            }
            struct Found: Decodable {
                let displayName: Name?
                let formattedAddress: String?
                let location: Coordinate
            }
            let places: [Found]?
        }
        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue(key, forHTTPHeaderField: "X-Goog-Api-Key")
        // A key restricted to iOS apps is matched against this header.
        request.setValue(Bundle.main.bundleIdentifier, forHTTPHeaderField: "X-Ios-Bundle-Identifier")
        request.setValue(Self.fields, forHTTPHeaderField: "X-Goog-FieldMask")
        let bias = near.map {
            Bias(circle: Circle(center: Coordinate(latitude: $0.latitude, longitude: $0.longitude), radius: Self.reach))
        }
        request.httpBody = try JSONEncoder().encode(Query(textQuery: text, locationBias: bias))
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else {
            fallBack("Google's search answered \(status) (is Places API (New) enabled for the key?); using Apple's")
            return nil
        }
        return try JSONDecoder().decode(Answer.self, from: data).places?.map { found in
            Result(
                place: .init(
                    name: found.displayName?.text ?? text, latitude: found.location.latitude,
                    longitude: found.location.longitude),
                detail: found.formattedAddress ?? "")
        } ?? []
    }

    private func fallBack(_ why: String) {
        source = .apple
        note = why
    }

    /// Counts one more Google search today and returns today's total.
    private func countToday() -> Int {
        let defaults = UserDefaults.standard
        let today = Date.now.formatted(.iso8601.year().month().day())
        let count = (defaults.string(forKey: "places-day") == today ? defaults.integer(forKey: "places-count") : 0) + 1
        defaults.set(today, forKey: "places-day")
        defaults.set(count, forKey: "places-count")
        return count
    }

    private func apple(_ text: String) async throws -> [Result] {
        let request = MKLocalSearch.Request()
        request.naturalLanguageQuery = text
        request.resultTypes = [.address, .pointOfInterest]
        if let near {
            request.region = MKCoordinateRegion(center: near, latitudinalMeters: Self.reach, longitudinalMeters: Self.reach)
        }
        return try await MKLocalSearch(request: request).start().mapItems.map { item in
            let coordinate = item.placemark.coordinate
            return Result(
                place: .init(name: item.name ?? text, latitude: coordinate.latitude, longitude: coordinate.longitude),
                detail: item.placemark.title ?? "")
        }
    }
}

/// Search and recent places, laid out like a maps app: the map fills the
/// screen, with the search bar across the top. While the rider types, the
/// first results (or, with nothing typed, the recent places) drop down from
/// the bar; with the keyboard away the results are pins on the map and rows
/// in a card at the bottom. Picking one frames it with the rider, and a
/// button starts guidance. Recent places are only pinned once picked.
struct PlaceSearchView: View {
    @ObservedObject var navigation: GoogleNavigation
    @StateObject private var search = PlaceSearch()
    @Environment(\.dismiss) private var dismiss
    @State private var camera: MapCameraPosition = .userLocation(fallback: .automatic)
    /// What Google's map shows: the same area as `camera`, or the rider.
    @State private var area: MKMapRect?
    @State private var selected: String?
    @FocusState private var typing: Bool

    /// The least the map shows across, in metres, however close the pins.
    private static let leastSpan: CLLocationDistance = 3_000
    /// Room left around the pins, as a share of what they span.
    private static let margin = 0.25
    /// The results card's share of the screen's height, at most.
    private static let cardShare = 0.36
    private static let cornerRadius: CGFloat = 20
    /// Results offered under the search bar while typing.
    private static let dropdownRows = 5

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
            let card = pinned.isEmpty || typing ? 0 : screen.size.height * Self.cardShare
            ZStack(alignment: .bottom) {
                Group {
                    if search.source == .google {
                        GoogleSearchMap(
                            pins: pinned, selected: $selected, area: area, rider: navigation.lastLocation,
                            covered: card)
                    } else {
                        Map(position: $camera, selection: $selected) {
                            UserAnnotation()
                            ForEach(pinned) { result in
                                Marker(result.place.name, coordinate: result.place.coordinate)
                                    .tint(Theme.red)
                                    .tag(result.id)
                            }
                        }
                        // The card covers the bottom, so the map frames above it.
                        .safeAreaPadding(.bottom, card)
                    }
                }
                // Under the search bar too: stopping at it left a black band.
                .ignoresSafeArea()
                if card > 0 {
                    VStack(spacing: 0) {
                        if let picked { routeButton(picked.place) }
                        ScrollView { rows(pinned) }
                    }
                    .frame(height: card)
                    .background(
                        Theme.surface
                            .clipShape(
                                UnevenRoundedRectangle(
                                    topLeadingRadius: Self.cornerRadius, topTrailingRadius: Self.cornerRadius)
                            )
                            .shadow(radius: 8)
                            .ignoresSafeArea(edges: .bottom))
                }
            }
        }
        .overlay(alignment: .top) {
            if typing, !listed.isEmpty {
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
                searchBar
                shortcuts
            }
        }
        .toolbar(.hidden, for: .navigationBar)
        .onAppear {
            navigation.requestLocation()
            search.near = navigation.lastLocation
            search.key = navigation.searchKey
            typing = true
        }
        // New results: show them all. A pick: show it with the rider.
        .onChange(of: search.results) { _, results in
            selected = nil
            frame(results.map(\.place.coordinate))
        }
        .onChange(of: selected) { _, _ in
            guard let picked else { return }
            typing = false
            withAnimation { frame([picked.place.coordinate]) }
        }
    }

    /// The whole width of the top: back, the text, and a button to clear it.
    private var searchBar: some View {
        HStack(spacing: 12) {
            Button {
                if typing { typing = false } else { dismiss() }
            } label: {
                Image(systemName: "chevron.left").fontWeight(.semibold)
            }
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
        .foregroundStyle(.primary)
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .background(Theme.surface, in: Capsule())
        .shadow(radius: 4)
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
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

    private func routeButton(_ place: GoogleNavigation.Place) -> some View {
        Button {
            go(to: place)
        } label: {
            Label("Route to \(place.name)", systemImage: "arrow.triangle.turn.up.right.diamond.fill")
                .lineLimit(1)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 4)
        }
        .buttonStyle(.borderedProminent)
        .foregroundStyle(Theme.background)
        .padding(.horizontal, 16)
        .padding(.top, 16)
        .padding(.bottom, 8)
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

    /// Moves the map to show these places together with the rider, with a
    /// margin, and never closer than `leastSpan`; with no places, to the
    /// rider alone.
    private func frame(_ places: [CLLocationCoordinate2D]) {
        let points = (places + [navigation.lastLocation].compactMap { $0 }).map(MKMapPoint.init)
        guard !places.isEmpty, let first = points.first else {
            camera = .userLocation(fallback: .automatic)
            area = nil
            return
        }
        var rect = points.dropFirst().reduce(MKMapRect(origin: first, size: .init())) {
            $0.union(MKMapRect(origin: $1, size: .init()))
        }
        let least = Self.leastSpan * MKMapPointsPerMeterAtLatitude(rect.origin.coordinate.latitude)
        let width = max(rect.width * (1 + 2 * Self.margin), least)
        let height = max(rect.height * (1 + 2 * Self.margin), least)
        rect = rect.insetBy(dx: (rect.width - width) / 2, dy: (rect.height - height) / 2)
        camera = .rect(rect)
        area = rect
    }

    private func go(to place: GoogleNavigation.Place) {
        navigation.start(to: place)
        dismiss()
    }
}
