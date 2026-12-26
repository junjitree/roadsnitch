import AVFoundation

/// A short sound on each handlebar press, mixed over the music. The default
/// is a click made here; the rider can import their own file, which stays in
/// the app's storage on the phone.
@MainActor
final class PressSound: ObservableObject {
    @Published var enabled: Bool {
        didSet { UserDefaults.standard.set(enabled, forKey: Self.enabledKey) }
    }
    /// Whether an imported sound replaces the default click.
    @Published private(set) var custom: Bool

    /// The default click: a tone that fades out fast.
    private static let sampleRate = 44_100.0
    private static let clickLength = 0.04
    private static let clickPitch = 1_800.0
    /// Time for the click to fall to about a third of its level.
    private static let clickFade = 0.008
    private static let clickLevel = 0.6
    /// Imported files above this size are refused: a press sound is short.
    private static let importLimit = 1_000_000

    private static let enabledKey = "press-sound-enabled"
    private static var customURL: URL {
        URL.applicationSupportDirectory.appending(path: "press-sound")
    }
    private static var clickURL: URL { URL.cachesDirectory.appending(path: "click.caf") }

    /// Wait past the sound's end before giving the audio session up.
    private static let releaseMargin = 0.1

    private let log: EventLog
    private var player: AVAudioPlayer?
    /// Gives the audio session up after a sound played while it ducks.
    private var release: Task<Void, Never>?
    /// The session was last seen set to lower other audio; for the log.
    private var ducking = false

    init(log: EventLog) {
        self.log = log
        enabled = UserDefaults.standard.object(forKey: Self.enabledKey) as? Bool ?? true
        custom = FileManager.default.fileExists(atPath: Self.customURL.path)
        do {
            // Mixed with Spotify rather than pausing it; the "audio"
            // background mode lets it play with the phone locked.
            try AVAudioSession.sharedInstance().setCategory(.playback, options: [.mixWithOthers])
        } catch {
            log.add("sound: audio session refused: \(error.localizedDescription)")
        }
        load()
    }

    func play() {
        guard enabled, let player else { return }
        do {
            try AVAudioSession.sharedInstance().setActive(true)
        } catch {
            log.add("sound: could not start audio: \(error.localizedDescription)")
            return
        }
        player.currentTime = 0
        if !player.play() { log.add("sound: did not play") }
        // The session is shared with Google's guidance. When it is set to
        // lower other audio, which this class never asks for, a click made
        // the music quiet for about ten seconds (seen at the bike with a
        // route running; which part sets the option was not confirmed).
        let ducks = AVAudioSession.sharedInstance().categoryOptions.contains(.duckOthers)
        if ducks != ducking {
            ducking = ducks
            log.add("sound: the audio session \(ducks ? "lowers" : "no longer lowers") other audio")
        }
        if ducks { releaseSession(after: player.duration) }
    }

    /// Give the audio session up once the sound is over, so that the music
    /// comes back up. Refused by iOS while something else in the app is
    /// still playing, such as a spoken direction, which then ends it itself.
    private func releaseSession(after seconds: TimeInterval) {
        release?.cancel()
        release = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds + Self.releaseMargin))
            guard !Task.isCancelled, let self, player?.isPlaying != true else { return }
            do {
                try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
            } catch {
                log.add("sound: audio session not given up: \(error.localizedDescription)")
            }
        }
    }

    /// Copies a file picked in Files into the app, if it plays.
    func importSound(from url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do {
            let data = try Data(contentsOf: url)
            guard data.count <= Self.importLimit else {
                log.add("sound: \(url.lastPathComponent) is \(data.count) bytes; the limit is \(Self.importLimit)")
                return
            }
            _ = try AVAudioPlayer(data: data)
            try FileManager.default.createDirectory(
                at: Self.customURL.deletingLastPathComponent(), withIntermediateDirectories: true)
            try data.write(to: Self.customURL, options: .atomic)
            custom = true
            load()
            log.add("sound: using \(url.lastPathComponent)")
        } catch {
            log.add("sound: could not use \(url.lastPathComponent): \(error.localizedDescription)")
        }
    }

    func useDefault() {
        do {
            try FileManager.default.removeItem(at: Self.customURL)
        } catch {
            log.add("sound: could not remove the imported sound: \(error.localizedDescription)")
        }
        custom = FileManager.default.fileExists(atPath: Self.customURL.path)
        load()
    }

    private func load() {
        do {
            if custom {
                player = try AVAudioPlayer(data: Data(contentsOf: Self.customURL))
            } else {
                if !FileManager.default.fileExists(atPath: Self.clickURL.path) {
                    try Self.writeClick(to: Self.clickURL)
                }
                player = try AVAudioPlayer(contentsOf: Self.clickURL)
            }
            player?.prepareToPlay()
        } catch {
            player = nil
            log.add("sound: could not load: \(error.localizedDescription)")
        }
    }

    private static func writeClick(to url: URL) throws {
        guard let format = AVAudioFormat(standardFormatWithSampleRate: sampleRate, channels: 1),
            let buffer = AVAudioPCMBuffer(
                pcmFormat: format, frameCapacity: AVAudioFrameCount(sampleRate * clickLength)),
            let samples = buffer.floatChannelData?[0]
        else { throw CocoaError(.featureUnsupported) }
        buffer.frameLength = buffer.frameCapacity
        for i in 0..<Int(buffer.frameLength) {
            let t = Double(i) / sampleRate
            samples[i] = Float(sin(2 * .pi * clickPitch * t) * exp(-t / clickFade) * clickLevel)
        }
        // The file is finished when it goes out of scope here.
        let file = try AVAudioFile(forWriting: url, settings: format.settings)
        try file.write(from: buffer)
    }
}
