import MapKit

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

    /// The rider starts to search: prefer results near here, and try
    /// Google's search again if an earlier search fell back to Apple's (a
    /// refusal may have been passing, and the day's limit is per day).
    func begin(near: CLLocationCoordinate2D?) {
        if let near { self.near = near }
        guard key != nil, source == .apple else { return }
        // Apple's results go with it: only Google's are drawn on its map.
        results = []
        source = .google
        note = ""
    }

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
