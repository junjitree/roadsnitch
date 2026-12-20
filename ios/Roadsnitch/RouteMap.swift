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

    func makeUIView(context: Context) -> RouteMapHost {
        let map = GMSMapView()
        // Before any other navigation call on the map, as Google advises.
        navigation.show(on: map)
        map.settings.isNavigationHeaderEnabled = false
        map.settings.compassButton = true
        map.isTrafficEnabled = true
        return RouteMapHost(map: map)
    }

    func updateUIView(_ host: RouteMapHost, context: Context) {}
}

/// Holds the map so the overview can wait for a size: asked of a map with
/// no size yet, it left the map blank until the rider touched it (seen on
/// the phone, 2026-12-20).
private final class RouteMapHost: UIView {
    private let map: GMSMapView
    private var framed = false

    init(map: GMSMapView) {
        self.map = map
        super.init(frame: .zero)
        addSubview(map)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not built from a storyboard") }

    override func layoutSubviews() {
        super.layoutSubviews()
        map.frame = bounds
        guard !framed, !bounds.isEmpty else { return }
        framed = true
        // The whole route first; Google's re-centre button follows the rider.
        map.cameraMode = .overview
    }
}
