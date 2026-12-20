import Foundation

/// The player endpoints of Spotify's Web API, used when App Remote cannot
/// connect: Spotify's servers relay commands to the Spotify app on this
/// phone, however that app was opened. Control needs Spotify Premium and a
/// network connection; the Spotify app must be running.
struct SpotifyWebAPI {
    struct Player: Equatable {
        let title: String
        let artist: String
        let playing: Bool
        /// The URI of the playlist or album it plays from, if any.
        let context: String?
        /// The album's cover, if Spotify lists one.
        let art: URL?
    }

    /// A Spotify Connect device on the account.
    struct Device: Decodable {
        let id: String?
        let name: String
        /// "Smartphone", "Computer", "Speaker", ...
        let type: String
        let is_active: Bool
        let is_restricted: Bool
    }

    enum Command {
        case play, pause, next, previous
    }

    /// One of the user's playlists: what the dash lists, and what Spotify
    /// plays it by.
    struct Playlist: Codable, Equatable {
        let name: String
        let uri: String

        /// The entry `likedSongs` makes, which is no playlist to Spotify.
        var isLikedSongs: Bool { uri.hasSuffix(SpotifyWebAPI.collectionSuffix) }
    }

    private static let collectionSuffix = ":collection"

    enum Failure: Error, CustomStringConvertible {
        /// The access token is no longer accepted.
        case unauthorized
        /// No Spotify app is active (404 NO_ACTIVE_DEVICE).
        case noActiveDevice
        case http(Int, String)

        var description: String {
            switch self {
            case .unauthorized: "access token refused"
            case .noActiveDevice: "Spotify is not active on any device: open it and play something"
            case let .http(status, message): "HTTP \(status): \(message)"
            }
        }
    }

    private static let host = "https://api.spotify.com/"
    private static let base = host + "v1/me/player"
    private static let playlistsURL = host + "v1/me/playlists"
    private static let profileURL = host + "v1/me"
    /// Playlists per request, the most Spotify gives at once.
    private static let playlistsPage = 50
    /// Per request; a press on the bike should fail visibly, not hang.
    static let timeout: TimeInterval = 10

    /// What is playing, or nil when no device has anything loaded.
    func player(token: String) async throws -> Player? {
        let data = try await request("GET", "", token: token)
        if data.isEmpty { return nil }
        struct Body: Decodable {
            struct Item: Decodable {
                struct Artist: Decodable { let name: String }
                struct Album: Decodable {
                    struct Image: Decodable { let url: String }
                    /// Widest first, as Spotify lists them.
                    let images: [Image]
                }

                let name: String
                /// Absent for podcast episodes.
                let artists: [Artist]?
                let album: Album?
            }

            struct Context: Decodable { let uri: String }

            let is_playing: Bool
            let item: Item?
            let context: Context?
        }
        let body = try JSONDecoder().decode(Body.self, from: data)
        guard let item = body.item else { return nil }
        return Player(
            title: item.name,
            artist: item.artists?.map(\.name).joined(separator: ", ") ?? "",
            playing: body.is_playing,
            context: body.context?.uri,
            art: item.album?.images.first.flatMap { URL(string: $0.url) })
    }

    func send(_ command: Command, token: String) async throws {
        switch command {
        case .play: _ = try await request("PUT", "/play", token: token)
        case .pause: _ = try await request("PUT", "/pause", token: token)
        case .next: _ = try await request("POST", "/next", token: token)
        case .previous: _ = try await request("POST", "/previous", token: token)
        }
    }

    /// The devices Spotify can play on right now.
    func devices(token: String) async throws -> [Device] {
        struct Body: Decodable { let devices: [Device] }
        let data = try await request("GET", "/devices", token: token)
        return try JSONDecoder().decode(Body.self, from: data).devices
    }

    /// Resume on one device, making it the active one.
    func play(on deviceID: String, token: String) async throws {
        let id = deviceID.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? deviceID
        _ = try await request("PUT", "/play?device_id=\(id)", token: token)
    }

    /// Play a playlist or album from its start, on one device (making it
    /// the active one) or on the active device.
    func play(context uri: String, on deviceID: String?, token: String) async throws {
        let body = try JSONEncoder().encode(["context_uri": uri])
        let device = deviceID.map {
            "?device_id=" + ($0.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? $0)
        }
        _ = try await send("PUT", Self.base + "/play" + (device ?? ""), body: body, token: token)
    }

    /// The user's playlists, their own and the ones they follow, in the
    /// order of their library. Needs the playlist-read scopes.
    func playlists(token: String) async throws -> [Playlist] {
        struct Page: Decodable {
            /// Spotify lists a playlist it can no longer read as null.
            let items: [Playlist?]
            let next: String?
        }
        var all: [Playlist] = []
        var url: String? = Self.playlistsURL + "?limit=\(Self.playlistsPage)"
        // `next` comes from Spotify's answer: the token only goes to its API.
        while let page = url, page.hasPrefix(Self.host) {
            let data = try await send("GET", page, body: nil, token: token)
            let body = try JSONDecoder().decode(Page.self, from: data)
            all += body.items.compactMap { $0 }
            url = body.next
        }
        return all
    }

    /// The user's Liked Songs as something to play. Spotify's API lists it
    /// with no playlist; its app reports it as the context
    /// `spotify:user:<id>:collection`, which the play endpoint is reported
    /// to take though its documentation does not name it.
    func likedSongs(token: String) async throws -> Playlist {
        struct Profile: Decodable { let id: String }
        let data = try await send("GET", Self.profileURL, body: nil, token: token)
        let id = try JSONDecoder().decode(Profile.self, from: data).id
        return Playlist(name: "Liked Songs", uri: "spotify:user:\(id)" + Self.collectionSuffix)
    }

    private func request(_ method: String, _ path: String, token: String) async throws -> Data {
        try await send(method, Self.base + path, body: method == "GET" ? nil : Data(), token: token)
    }

    private func send(_ method: String, _ url: String, body: Data?, token: String) async throws -> Data {
        guard let url = URL(string: url) else { throw Failure.http(0, "bad URL") }
        var request = URLRequest(url: url, timeoutInterval: Self.timeout)
        request.httpMethod = method
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        if let body {
            request.httpBody = body
            if !body.isEmpty { request.setValue("application/json", forHTTPHeaderField: "Content-Type") }
        }
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        switch status {
        case 200 ..< 300: return data
        case 401: throw Failure.unauthorized
        case 404: throw Failure.noActiveDevice
        default:
            struct Body: Decodable {
                struct Error: Decodable { let message: String }
                let error: Error
            }
            let message = (try? JSONDecoder().decode(Body.self, from: data))?.error.message
            throw Failure.http(status, message ?? String(decoding: data, as: UTF8.self))
        }
    }
}
