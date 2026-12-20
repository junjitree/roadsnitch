import GoogleMaps
import GoogleNavigation
import SwiftUI

/// The route on Google's map, for the rider who takes the phone out: the
/// dash already shows the next turn, so this shows the whole route, traffic
/// and the arrival time, without the turn banner.
struct RouteMapScreen: View {
    @ObservedObject var navigation: GoogleNavigation
    @Environment(\.dismiss) private var dismiss
    @State private var overviews = 0

    var body: some View {
        NavigationStack {
            RouteMap(navigation: navigation, overviews: overviews)
                .ignoresSafeArea(edges: .bottom)
                .navigationTitle(navigation.destination.map { "To \($0.name)" } ?? "Route")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close") { dismiss() }
                    }
                    ToolbarItem(placement: .bottomBar) {
                        Button("Whole route") { overviews += 1 }
                    }
                    ToolbarItem(placement: .destructiveAction) {
                        Button("End route", role: .destructive) {
                            navigation.stop()
                            dismiss()
                        }
                        .foregroundStyle(Theme.red)
                    }
                }
        }
        .themed()
    }
}

/// Google's navigation map, driven by the session that guides the dash.
private struct RouteMap: UIViewRepresentable {
    let navigation: GoogleNavigation
    /// Goes up each time the rider asks for the whole route.
    let overviews: Int

    /// Street level, until Google's following camera takes over.
    private static let openingZoom: Float = 15

    final class Coordinator {
        var overviews = 0
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> GMSMapView {
        // A map made with no size and no camera stayed blank until touched
        // (seen on the phone, 2026-12-20, in overview and in following), so
        // it starts screen-sized and looking at the rider.
        let options = GMSMapViewOptions()
        options.frame = UIScreen.main.bounds
        if let here = navigation.lastLocation {
            options.camera = GMSCameraPosition(target: here, zoom: Self.openingZoom)
        }
        let map = GMSMapView(options: options)
        // Before any other navigation call on the map, as Google advises.
        navigation.show(on: map)
        map.settings.isNavigationHeaderEnabled = false
        map.settings.compassButton = true
        map.isTrafficEnabled = true
        return map
    }

    /// The map opens following the rider, Google's default. Opening on the
    /// overview left it blank until touched, even once it had a size (seen
    /// on the phone, 2026-12-20), so the overview is only set on request.
    func updateUIView(_ map: GMSMapView, context: Context) {
        guard overviews != context.coordinator.overviews else { return }
        context.coordinator.overviews = overviews
        map.cameraMode = .overview
    }
}
