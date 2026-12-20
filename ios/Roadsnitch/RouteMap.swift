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

    /// Room left for Google's card of time and distance, which it draws
    /// at the bottom of the map while guiding.
    private static let footerClearance: CGFloat = 130
    private static let cornerRadius: CGFloat = 20

    var body: some View {
        RouteMap(navigation: navigation, guiding: navigation.guiding, overviews: overviews)
            // Under the bar too: stopping at it left a black band there.
            .ignoresSafeArea()
            // The same bar as the place search.
            .safeAreaInset(edge: .top, spacing: 0) {
                HStack(spacing: 12) {
                    Button {
                        dismiss()
                    } label: {
                        Image(systemName: "chevron.left").fontWeight(.semibold)
                    }
                    Text(navigation.destination.map { "To \($0.name)" } ?? "Route").lineLimit(1)
                    Spacer()
                }
                .foregroundStyle(.primary)
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                .background(Theme.surface, in: Capsule())
                .shadow(radius: 4)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
            }
            .overlay(alignment: .bottom) {
                if navigation.guiding { controls } else { preview }
            }
            .themed()
    }

    /// Before the start: the route's time and distance, and the choice.
    private var preview: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(navigation.summary.isEmpty ? "Route ready" : navigation.summary).font(.title3.weight(.semibold))
            HStack(spacing: 12) {
                Button {
                    navigation.go()
                } label: {
                    Label("Start", systemImage: "location.north.fill").frame(maxWidth: .infinity).padding(.vertical, 4)
                }
                .buttonStyle(.borderedProminent)
                .foregroundStyle(Theme.background)
                Button("Cancel", action: end).foregroundStyle(Theme.red).padding(.horizontal, 8)
            }
        }
        .padding(16)
        .background(
            Theme.surface
                .clipShape(
                    UnevenRoundedRectangle(topLeadingRadius: Self.cornerRadius, topTrailingRadius: Self.cornerRadius)
                )
                .shadow(radius: 8)
                .ignoresSafeArea(edges: .bottom))
    }

    /// While guiding, above Google's card: leave the route on the left, see
    /// all of it on the right.
    private var controls: some View {
        HStack {
            Button(action: end) {
                Label("Exit", systemImage: "xmark")
                    .font(.subheadline.weight(.semibold))
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .background(Theme.red, in: Capsule())
            }
            .foregroundStyle(Theme.background)
            Spacer()
            Button {
                overviews += 1
            } label: {
                Image(systemName: "point.topleft.down.to.point.bottomright.curvepath")
                    .font(.title3)
                    .padding(12)
                    .background(Theme.surface, in: Circle())
            }
            .foregroundStyle(.primary)
            .accessibilityLabel("Route overview")
        }
        .shadow(radius: 3)
        .padding(.horizontal, 12)
        .padding(.bottom, Self.footerClearance)
    }

    private func end() {
        navigation.stop()
        dismiss()
    }
}

/// Google's navigation map, driven by the session that guides the dash.
private struct RouteMap: UIViewRepresentable {
    let navigation: GoogleNavigation
    /// False while the route is only previewed.
    let guiding: Bool
    /// Goes up each time the rider asks for the whole route.
    let overviews: Int

    /// Street level, until Google's following camera takes over.
    private static let openingZoom: Float = 15

    final class Coordinator {
        var overviews = 0
        var guiding = false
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
        // Day colours at any hour, as the place search's map has: Google's
        // navigation map otherwise goes dark at night, and the rider
        // preferred the two alike.
        map.lightingMode = .normal
        // A preview shows the whole route; guidance follows the rider.
        context.coordinator.guiding = guiding
        if !guiding { map.cameraMode = .overview }
        return map
    }

    func updateUIView(_ map: GMSMapView, context: Context) {
        if guiding != context.coordinator.guiding {
            context.coordinator.guiding = guiding
            map.cameraMode = guiding ? .following : .overview
        }
        guard overviews != context.coordinator.overviews else { return }
        context.coordinator.overviews = overviews
        map.cameraMode = .overview
    }
}
