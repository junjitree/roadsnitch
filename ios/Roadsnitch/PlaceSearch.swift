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

/// Search and recent places, pinned on a map; picking one selects it, and
/// a button starts guidance to it.
struct PlaceSearchView: View {
    @ObservedObject var navigation: GoogleNavigation
    @StateObject private var search = PlaceSearch()
    @Environment(\.dismiss) private var dismiss
    @State private var camera: MapCameraPosition = .automatic
    @State private var selected: String?

    /// How close the map goes to a selected place, in metres across.
    private static let closeUp: CLLocationDistance = 1_500
    /// The map's share of the screen's height.
    private static let mapShare = 0.4

    private var shown: [PlaceSearch.Result] {
        search.query.isEmpty ? navigation.recents.map { .init(place: $0, detail: "") } : search.results
    }

    var body: some View {
        GeometryReader { screen in
            VStack(spacing: 0) {
                Map(position: $camera, selection: $selected) {
                    UserAnnotation()
                    ForEach(shown) { result in
                        Marker(result.place.name, coordinate: result.place.coordinate).tag(result.id)
                    }
                }
                .frame(height: screen.size.height * Self.mapShare)
                List {
                    Section(search.query.isEmpty && !shown.isEmpty ? "Recent" : "") {
                        ForEach(shown) { result in
                            Button {
                                selected = result.id
                            } label: {
                                HStack {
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
            }
        }
        .safeAreaInset(edge: .bottom) {
            if let place = shown.first(where: { $0.id == selected })?.place {
                Button("Route to \(place.name)") { go(to: place) }
                    .buttonStyle(.borderedProminent)
                    .padding()
            }
        }
        .searchable(text: $search.query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Where to?")
        .navigationTitle("Navigate")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            navigation.requestLocation()
            search.near = navigation.lastLocation
        }
        // New results: show them all. A pick: go close to it.
        .onChange(of: shown) { _, _ in
            selected = nil
            camera = .automatic
        }
        .onChange(of: selected) { _, id in
            guard let place = shown.first(where: { $0.id == id })?.place else { return }
            withAnimation {
                camera = .region(
                    MKCoordinateRegion(
                        center: place.coordinate, latitudinalMeters: Self.closeUp, longitudinalMeters: Self.closeUp))
            }
        }
    }

    private func go(to place: GoogleNavigation.Place) {
        navigation.start(to: place)
        dismiss()
    }
}
