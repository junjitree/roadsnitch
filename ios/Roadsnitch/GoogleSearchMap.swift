import GoogleMaps
import MapKit
import SwiftUI

/// Google's map for the place search, with Google's places as pins.
struct GoogleSearchMap: UIViewRepresentable {
    let pins: [PlaceSearch.Result]
    @Binding var selected: String?
    /// The area to show, or nil for the rider.
    let area: MKMapRect?
    let rider: CLLocationCoordinate2D?
    /// How much of the bottom the results card covers, in points.
    let covered: CGFloat

    /// Street level, for the rider alone.
    private static let riderZoom: Float = 14

    final class Coordinator: NSObject, GMSMapViewDelegate {
        var parent: GoogleSearchMap
        var markers: [GMSMarker] = []
        var pins: [PlaceSearch.Result] = []
        var area: MKMapRect?
        var covered: CGFloat = -1

        init(_ parent: GoogleSearchMap) { self.parent = parent }

        func mapView(_ mapView: GMSMapView, didTap marker: GMSMarker) -> Bool {
            parent.selected = marker.userData as? String
            return true
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> GMSMapView {
        // Screen-sized and with a camera from the start: a map made with
        // neither stayed blank until touched (see `RouteMap`).
        let options = GMSMapViewOptions()
        options.frame = UIScreen.main.bounds
        if let rider { options.camera = GMSCameraPosition(target: rider, zoom: Self.riderZoom) }
        let map = GMSMapView(options: options)
        map.isMyLocationEnabled = true
        map.delegate = context.coordinator
        return map
    }

    func updateUIView(_ map: GMSMapView, context: Context) {
        let state = context.coordinator
        state.parent = self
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
        for marker in state.markers {
            marker.zIndex = marker.userData as? String == selected ? 1 : 0
        }
        let sameArea: Bool
        switch (state.area, area) {
        case (nil, nil): sameArea = true
        case let (old?, new?): sameArea = MKMapRectEqualToRect(old, new)
        default: sameArea = false
        }
        guard !sameArea || state.covered != covered else { return }
        state.area = area
        state.covered = covered
        map.padding = UIEdgeInsets(top: 0, left: 0, bottom: covered, right: 0)
        if let area {
            let corner = MKMapPoint(x: area.maxX, y: area.maxY).coordinate
            let bounds = GMSCoordinateBounds(coordinate: area.origin.coordinate, coordinate: corner)
            map.animate(with: GMSCameraUpdate.fit(bounds, withPadding: 0))
        } else if let rider {
            map.animate(to: GMSCameraPosition(target: rider, zoom: Self.riderZoom))
        }
    }
}
