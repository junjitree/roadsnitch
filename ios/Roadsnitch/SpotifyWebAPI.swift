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

    private static let base = "https://api.spotify.com/v1/me/player"
    /// Per request; a press on the bike should fail visibly, not hang.
    static let timeout: TimeInterval = 10

    /// What is playing, or nil when no device has anything loaded.
    func player(token: String) async throws -> Player? {
        let data = try await request("GET", "", token: token)
        if data.isEmpty { return nil }
        struct Body: Decodable {
            struct Item: Decodable {
                struct Artist: Decodable { let name: String }
                let name: String
                /// Absent for podcast episodes.
                let artists: [Artist]?
            }

            let is_playing: Bool
            let item: Item?
        }
        let body = try JSONDecoder().decode(Body.self, from: data)
        guard let item = body.item else { return nil }
        return Player(
            title: item.name,
            artist: item.artists?.map(\.name).joined(separator: ", ") ?? "",
            playing: body.is_playing)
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

    private func request(_ method: String, _ path: String, token: String) async throws -> Data {
        var request = URLRequest(url: URL(string: Self.base + path)!, timeoutInterval: Self.timeout)
        request.httpMethod = method
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        if method != "GET" { request.httpBody = Data() }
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
