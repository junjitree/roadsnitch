import MapKit
import SwiftUI

/// Place search through Apple's MapKit, which is free; Google's Places API
/// would be a second billed product. Results follow the typed text, each
/// with its position, so they can be pinned on a map before one is chosen.
@MainActor
final class PlaceSearch: ObservableObject {
    struct Result: Identifiable, Hashable {
        let place: GoogleNavigation.Place
        /// The address, to tell places of one name apart.
        let detail: String
        var id: String { place.id }
    }

    /// How long typing must pause before a search is sent.
    private static let pause: Duration = .milliseconds(400)
    /// How far around the rider results are preferred, in metres.
    private static let reach: CLLocationDistance = 50_000

    @Published var query = "" {
        didSet { search() }
    }
    @Published private(set) var results: [Result] = []
    @Published private(set) var error = ""
    /// Where to prefer results, if known.
    var near: CLLocationCoordinate2D?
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
            let request = MKLocalSearch.Request()
            request.naturalLanguageQuery = text
            request.resultTypes = [.address, .pointOfInterest]
            if let near {
                request.region = MKCoordinateRegion(
                    center: near, latitudinalMeters: Self.reach, longitudinalMeters: Self.reach)
            }
            do {
                let response = try await MKLocalSearch(request: request).start()
                guard !Task.isCancelled else { return }
                results = response.mapItems.map { item in
                    let coordinate = item.placemark.coordinate
                    return Result(
                        place: .init(
                            name: item.name ?? text, latitude: coordinate.latitude, longitude: coordinate.longitude),
                        detail: item.placemark.title ?? "")
                }
                error = results.isEmpty ? "Nothing found" : ""
            } catch {
                guard !Task.isCancelled else { return }
                results = []
                self.error = "Search failed: \(error.localizedDescription)"
            }
        }
    }
}

/// Search and recent places, laid out like a maps app: the map fills the
/// screen with the results as pins, the search field sits on top and the
/// results in a panel at the bottom. Picking one frames it with the rider,
/// and a button starts guidance to it.
struct PlaceSearchView: View {
    @ObservedObject var navigation: GoogleNavigation
    @StateObject private var search = PlaceSearch()
    @Environment(\.dismiss) private var dismiss
    @State private var camera: MapCameraPosition = .automatic
    @State private var selected: String?
    @State private var expanded = false
    @FocusState private var typing: Bool

    /// The least the map shows across, in metres, however close the pins.
    private static let leastSpan: CLLocationDistance = 3_000
    /// Room left around the pins, as a share of what they span.
    private static let margin = 0.25
    /// The results panel's share of the screen's height, small and large.
    private static let panelShares = (small: 0.34, large: 0.7)

    private var shown: [PlaceSearch.Result] {
        search.query.isEmpty ? navigation.recents.map { .init(place: $0, detail: "") } : search.results
    }

    private var picked: GoogleNavigation.Place? { shown.first { $0.id == selected }?.place }

    var body: some View {
        GeometryReader { screen in
            let panel = screen.size.height * (expanded ? Self.panelShares.large : Self.panelShares.small)
            ZStack(alignment: .bottom) {
                Map(position: $camera, selection: $selected) {
                    UserAnnotation()
                    ForEach(shown) { result in
                        Marker(result.place.name, coordinate: result.place.coordinate).tag(result.id)
                    }
                }
                // The panel covers the bottom, so the map frames above it.
                .safeAreaPadding(.bottom, panel)
                .ignoresSafeArea(edges: .bottom)
                results.frame(height: panel)
            }
        }
        .toolbar {
            ToolbarItem(placement: .principal) {
                HStack {
                    Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                    TextField("Where to?", text: $search.query)
                        .focused($typing)
                        .submitLabel(.search)
                        .autocorrectionDisabled()
                    if !search.query.isEmpty {
                        Button {
                            search.query = ""
                        } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                        }
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(.regularMaterial, in: Capsule())
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(.hidden, for: .navigationBar)
        .onAppear {
            navigation.requestLocation()
            search.near = navigation.lastLocation
            typing = navigation.recents.isEmpty
            frame(shown.map(\.place.coordinate))
        }
        // New results: show them all. A pick: show it with the rider.
        .onChange(of: shown) { _, places in
            selected = nil
            frame(places.map(\.place.coordinate))
        }
        .onChange(of: selected) { _, _ in
            guard let picked else { return }
            typing = false
            withAnimation { frame([picked.coordinate]) }
        }
    }

    private var results: some View {
        VStack(spacing: 0) {
            Button {
                withAnimation { expanded.toggle() }
            } label: {
                Capsule().fill(.secondary).frame(width: 36, height: 5).padding(8).frame(maxWidth: .infinity)
            }
            if let picked {
                Button {
                    go(to: picked)
                } label: {
                    Label("Route to \(picked.name)", systemImage: "arrow.triangle.turn.up.right.diamond.fill")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .padding(.horizontal)
                .padding(.bottom, 8)
            }
            List {
                Section(search.query.isEmpty && !shown.isEmpty ? "Recent" : "") {
                    ForEach(shown) { result in
                        Button {
                            selected = result.id
                        } label: {
                            HStack {
                                Image(systemName: "mappin.circle.fill").foregroundStyle(.red)
                                VStack(alignment: .leading) {
                                    Text(result.place.name)
                                    if !result.detail.isEmpty {
                                        Text(result.detail).font(.caption).foregroundStyle(.secondary)
                                    }
                                }
                                Spacer()
                                if selected == result.id { Image(systemName: "checkmark") }
                            }
                        }
                        .foregroundStyle(.primary)
                    }
                }
                if !search.error.isEmpty {
                    Text(search.error).font(.footnote).foregroundStyle(.secondary)
                }
            }
            .listStyle(.plain)
        }
        .background(.regularMaterial, in: UnevenRoundedRectangle(topLeadingRadius: 16, topTrailingRadius: 16))
    }

    /// Moves the map to show these places together with the rider, with a
    /// margin, and never closer than `leastSpan`.
    private func frame(_ places: [CLLocationCoordinate2D]) {
        let points = (places + [navigation.lastLocation].compactMap { $0 }).map(MKMapPoint.init)
        guard !places.isEmpty, let first = points.first else {
            camera = .automatic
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
    }

    private func go(to place: GoogleNavigation.Place) {
        navigation.start(to: place)
        dismiss()
    }
}
