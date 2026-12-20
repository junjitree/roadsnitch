import MapKit
import SwiftUI

/// Place search through Apple's MapKit, which is free; Google's Places API
/// would be a second billed product. Suggestions follow the typed text;
/// picking one looks up where it is.
@MainActor
final class PlaceSearch: NSObject, ObservableObject {
    @Published var query = "" {
        didSet { completer.queryFragment = query }
    }
    @Published private(set) var suggestions: [MKLocalSearchCompletion] = []
    @Published private(set) var error = ""
    private let completer = MKLocalSearchCompleter()

    override init() {
        super.init()
        completer.resultTypes = [.address, .pointOfInterest]
        completer.delegate = self
    }

    /// Where a suggestion is, or nil (with `error` set) if MapKit cannot say.
    func place(for suggestion: MKLocalSearchCompletion) async -> GoogleNavigation.Place? {
        do {
            let response = try await MKLocalSearch(request: MKLocalSearch.Request(completion: suggestion)).start()
            guard let item = response.mapItems.first else {
                error = "No location for \(suggestion.title)"
                return nil
            }
            let coordinate = item.placemark.coordinate
            return .init(
                name: item.name ?? suggestion.title, latitude: coordinate.latitude, longitude: coordinate.longitude)
        } catch {
            self.error = "Search failed: \(error.localizedDescription)"
            return nil
        }
    }
}

extension PlaceSearch: MKLocalSearchCompleterDelegate {
    nonisolated func completerDidUpdateResults(_ completer: MKLocalSearchCompleter) {
        let results = completer.results
        Task { @MainActor in
            suggestions = results
            error = ""
        }
    }

    nonisolated func completer(_ completer: MKLocalSearchCompleter, didFailWithError error: Error) {
        let message = error.localizedDescription
        Task { @MainActor in self.error = message }
    }
}

/// Search, recent places, and starting guidance to the one picked.
struct PlaceSearchView: View {
    @ObservedObject var navigation: GoogleNavigation
    @StateObject private var search = PlaceSearch()
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        List {
            if search.query.isEmpty {
                if !navigation.recents.isEmpty {
                    Section("Recent") {
                        ForEach(navigation.recents) { place in
                            Button(place.name) { go(to: place) }
                        }
                    }
                }
            } else {
                Section {
                    ForEach(search.suggestions, id: \.self) { suggestion in
                        Button {
                            Task {
                                if let place = await search.place(for: suggestion) { go(to: place) }
                            }
                        } label: {
                            VStack(alignment: .leading) {
                                Text(suggestion.title)
                                Text(suggestion.subtitle).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
            if !search.error.isEmpty {
                Text(search.error).font(.footnote).foregroundStyle(.secondary)
            }
        }
        .searchable(text: $search.query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Where to?")
        .navigationTitle("Navigate")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear(perform: navigation.requestLocation)
    }

    private func go(to place: GoogleNavigation.Place) {
        navigation.start(to: place)
        dismiss()
    }
}
