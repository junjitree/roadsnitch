import CoreLocation
import Foundation

/// The weather for the dash's weather page, from Open-Meteo: free and
/// without a key, for non-commercial use, and to be credited where its data
/// shows (its terms and licence pages, read 2026-12-22).
@MainActor
final class WeatherSource {
    /// What the dash's page takes: `roadsnitch_screens_set_weather`.
    struct Forecast {
        let fahrenheit: Bool
        /// Now, then the hours of `ahead` that were answered.
        let hours: [RsWeatherHour]
    }

    private enum Failure: Error {
        case badURL
        case http(Int)
        case empty
    }

    /// One reading, or a list of them, as Open-Meteo names its variables.
    private struct Readings<Value: Decodable>: Decodable {
        let temperature: Value
        let code: Value
        let day: Value

        enum CodingKeys: String, CodingKey, CaseIterable {
            case temperature = "temperature_2m"
            case code = "weather_code"
            case day = "is_day"
        }
    }

    private struct Answer: Decodable {
        let current: Readings<Double>?
        /// From the current hour on, one entry an hour.
        let hourly: Readings<[Double?]>?
    }

    private static let endpoint = "https://api.open-meteo.com/v1/forecast"
    private static let variables = Readings<Double>.CodingKeys.allCases.map(\.rawValue).joined(separator: ",")
    /// The hours after now that the page steps through.
    private static let ahead = [1, 2, 3, 6, 9, 12]
    private static let timeout: TimeInterval = 10
    /// The position is sent rounded to this many decimal places, about a
    /// kilometre: all a forecast needs, and all Open-Meteo should learn.
    private static let positionFormat = "%.2f"

    private let log: EventLog
    /// Counts the fetches, so an answer to an earlier one is dropped.
    private var asked = 0

    init(log: EventLog) { self.log = log }

    /// Fetch the weather at a position and report it, or nil if it cannot
    /// be had. Nothing is reported if it is asked for again meanwhile.
    func fetch(at coordinate: CLLocationCoordinate2D?, report: @escaping (Forecast?) -> Void) {
        asked += 1
        let asked = asked
        guard let coordinate else {
            log.add("weather: the phone's position is not known")
            report(nil)
            return
        }
        let fahrenheit = Locale.current.measurementSystem == .us
        Task {
            var forecast: Forecast?
            do {
                let hours = try await Self.hours(at: coordinate, fahrenheit: fahrenheit)
                forecast = Forecast(fahrenheit: fahrenheit, hours: hours)
            } catch {
                // A network error in full names the address asked for, which
                // holds the position.
                log.add("weather: \((error as? Failure).map { "\($0)" } ?? error.localizedDescription)")
            }
            guard asked == self.asked else { return }
            report(forecast)
        }
    }

    private static func hours(
        at coordinate: CLLocationCoordinate2D, fahrenheit: Bool
    ) async throws -> [RsWeatherHour] {
        guard var components = URLComponents(string: endpoint) else { throw Failure.badURL }
        components.queryItems = [
            .init(name: "latitude", value: String(format: positionFormat, coordinate.latitude)),
            .init(name: "longitude", value: String(format: positionFormat, coordinate.longitude)),
            .init(name: "current", value: variables),
            .init(name: "hourly", value: variables),
            // The current hour and each after it, up to the last shown.
            .init(name: "forecast_hours", value: String((ahead.max() ?? 0) + 1)),
            .init(name: "temperature_unit", value: fahrenheit ? "fahrenheit" : "celsius"),
        ]
        guard let url = components.url else { throw Failure.badURL }
        let (data, response) = try await URLSession.shared.data(for: URLRequest(url: url, timeoutInterval: timeout))
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else { throw Failure.http(status) }
        let answer = try JSONDecoder().decode(Answer.self, from: data)
        let hourly = answer.hourly
        func hour(_ ahead: Int) -> RsWeatherHour? {
            guard let hourly, hourly.temperature.indices.contains(ahead), hourly.code.indices.contains(ahead),
                hourly.day.indices.contains(ahead)
            else { return nil }
            return reading(ahead, hourly.temperature[ahead], hourly.code[ahead], hourly.day[ahead])
        }
        let now = answer.current.flatMap { reading(0, $0.temperature, $0.code, $0.day) } ?? hour(0)
        let hours = [now].compactMap { $0 } + ahead.compactMap(hour)
        guard !hours.isEmpty else { throw Failure.empty }
        return hours
    }

    /// One hour for the dash, or nil if a value is missing or out of range.
    private static func reading(
        _ ahead: Int, _ temperature: Double?, _ code: Double?, _ day: Double?
    ) -> RsWeatherHour? {
        guard let temperature, let code, let day, let degrees = Int16(exactly: temperature.rounded()),
            let code = UInt8(exactly: code), let ahead = UInt8(exactly: ahead)
        else { return nil }
        return RsWeatherHour(degrees: degrees, hours_ahead: ahead, code: code, day: day == 0 ? 0 : 1)
    }
}
