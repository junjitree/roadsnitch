import SwiftUI

/// The app's colours: Tokyo Night, in its "night" variant. The app is dark
/// whatever the phone's setting; the dash keeps its own palette.
enum Theme {
    static let background = Color(rgb: 0x1A1B26)
    /// Rows, cards and the search bar.
    static let surface = Color(rgb: 0x24283B)
    static let text = Color(rgb: 0xC0CAF5)
    /// Secondary text: statuses, addresses, timestamps.
    static let dim = Color(rgb: 0x565F89)
    /// Buttons, links, switches.
    static let blue = Color(rgb: 0x7AA2F7)
    /// Destructive actions, errors and map pins.
    static let red = Color(rgb: 0xF7768E)
    static let green = Color(rgb: 0x9ECE6A)
    static let yellow = Color(rgb: 0xE0AF68)
    static let magenta = Color(rgb: 0xBB9AF7)

    /// A log line's colour, by what it reports, as a terminal would.
    static func log(_ line: String) -> Color {
        let lower = line.lowercased()
        if ["failed", "refused", "error", "timed out", "not permitted"].contains(where: lower.contains) { return red }
        if lower.contains("warning") || lower.contains("retry") { return yellow }
        if line.contains("press") { return blue }
        if line.contains("Spotify") { return green }
        if line.contains("navigation:") { return magenta }
        if line.contains("→") || line.contains("←") { return dim }
        return text
    }
}

extension Color {
    /// A colour from `0xRRGGBB`.
    init(rgb: UInt32) {
        self.init(
            red: Double((rgb >> 16) & 0xFF) / 255, green: Double((rgb >> 8) & 0xFF) / 255,
            blue: Double(rgb & 0xFF) / 255)
    }
}

extension View {
    /// The theme for a whole screen stack: dark, with its text and tint.
    func themed() -> some View {
        preferredColorScheme(.dark)
            .tint(Theme.blue)
            .foregroundStyle(Theme.text, Theme.dim)
    }
}
