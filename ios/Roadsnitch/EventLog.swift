import Foundation

/// What the app did and saw, on screen and shareable: with no Mac there is
/// no Xcode console, so this log is how a run at the bike gets debugged.
///
/// Kept in a file as well, so a run iOS ended (or the rider force-quit) is
/// still there after the next launch: each launch starts with a dated marker
/// line below the previous runs.
final class EventLog: ObservableObject {
    /// Oldest lines are dropped past this, on screen and in the file, to
    /// bound memory and storage on long rides.
    static let maxLines = 5000

    @Published private(set) var lines: [String] = []

    private let clock: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "HH:mm:ss.SSS"
        return f
    }()

    private static let receiverKey = "log-receiver"
    /// Where the live log goes, as `LogUplink` takes it; empty for nowhere.
    /// Read at launch.
    @Published var receiver = UserDefaults.standard.string(forKey: EventLog.receiverKey) ?? "" {
        didSet { UserDefaults.standard.set(receiver, forKey: Self.receiverKey) }
    }
    /// Live copy of each line to another machine, when the rider named one.
    private let uplink = LogUplink(UserDefaults.standard.string(forKey: EventLog.receiverKey) ?? "")
    /// Whether lines go to the rider's own receiver, which marks the app as
    /// being debugged: what the screens say is only logged then.
    var live: Bool { uplink != nil }
    private let url: URL?
    private var file: FileHandle?
    /// Lines written to the file since it was last rewritten to `lines`.
    private var appended = 0

    init() {
        url = try? FileManager.default
            .url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
            .appendingPathComponent("events.log")
        if let url, let previous = try? String(contentsOf: url, encoding: .utf8) {
            lines = Array(previous.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
                .filter { !$0.isEmpty }.suffix(Self.maxLines))
        }
        rewrite()
        let launch = ISO8601DateFormatter.string(from: Date(), timeZone: .current, formatOptions: [.withInternetDateTime])
        add("=== launch \(launch) ===")
    }

    func add(_ message: String) {
        let line = "\(clock.string(from: Date())) \(message)"
        lines.append(line)
        if lines.count > Self.maxLines {
            lines.removeFirst(lines.count - Self.maxLines)
        }
        do {
            try file?.write(contentsOf: Data((line + "\n").utf8))
        } catch {
            // Keep going on screen; the next rewrite retries the file.
            file = nil
        }
        appended += 1
        uplink?.send(line)
        // Trim the file to the lines on screen once it holds about twice
        // as many.
        if appended > Self.maxLines { rewrite() }
    }

    var text: String { lines.joined(separator: "\n") }

    func clear() {
        lines.removeAll()
        rewrite()
    }

    /// Replace the file with `lines` and reopen it for appending. Readable
    /// after the first unlock, since a background relaunch by the dash comes
    /// with the phone locked. Without a file the log stays on screen only.
    private func rewrite() {
        try? file?.close()
        file = nil
        appended = 0
        guard let url else { return }
        let body = lines.isEmpty ? "" : lines.joined(separator: "\n") + "\n"
        do {
            try Data(body.utf8).write(to: url, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
            file = try FileHandle(forWritingTo: url)
            try file?.seekToEnd()
        } catch {
            file = nil
            lines.append("\(clock.string(from: Date())) log file unavailable: \(error.localizedDescription)")
        }
    }
}

extension Data {
    var hex: String { map { String(format: "%02x", $0) }.joined() }
}
