import GoogleMaps
import GoogleNavigation
import SwiftUI

/// The route on Google's map, for the rider who takes the phone out: the
/// dash already shows the next turn, so this shows the whole route, traffic
/// and the arrival time, without the turn banner.
struct RouteMapScreen: View {
    @ObservedObject var navigation: GoogleNavigation
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            RouteMap(navigation: navigation)
                .ignoresSafeArea(edges: .bottom)
                .navigationTitle(navigation.destination.map { "To \($0.name)" } ?? "Route")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close") { dismiss() }
                    }
                    ToolbarItem(placement: .destructiveAction) {
                        Button("End route", role: .destructive) {
                            navigation.stop()
                            dismiss()
                        }
                    }
                }
        }
    }
}

/// Google's navigation map, driven by the session that guides the dash.
private struct RouteMap: UIViewRepresentable {
    let navigation: GoogleNavigation

    func makeUIView(context: Context) -> GMSMapView {
        let map = GMSMapView()
        // Before any other navigation call on the map, as Google advises.
        navigation.show(on: map)
        map.settings.isNavigationHeaderEnabled = false
        map.settings.compassButton = true
        map.isTrafficEnabled = true
        // The whole route first; Google's re-centre button follows the rider.
        map.cameraMode = .overview
        return map
    }

    func updateUIView(_ map: GMSMapView, context: Context) {}
}
