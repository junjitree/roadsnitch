import SwiftUI

@main
struct RoadsnitchApp: App {
    @StateObject private var model = AppModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            NavigationScreen(model: model, navigation: model.navigation, spotify: model.spotify, dash: model.dash)
                .onOpenURL { model.spotify.handle(url: $0) }
                .background(SystemVolumeHost(volume: model.volume).frame(width: 1, height: 1).opacity(0.01))
        }
        .onChange(of: scenePhase) { _, phase in
            switch phase {
            case .active:
                model.spotify.connect()
                model.spotify.refreshPlaylists()
                // The map is the main page, and shows where the rider is.
                if model.navigation.hasKey { model.navigation.requestLocation() }
            case .background:
                // Spotify stays connected, against its advice to apps: the
                // phone is locked for the whole ride.
                model.navigation.restLocation()
            default: break
            }
        }
    }
}
