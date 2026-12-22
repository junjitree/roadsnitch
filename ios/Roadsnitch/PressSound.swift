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

    /// How long after the sound ends the audio is given back.
    private static let releaseMargin = 0.1

    private static let enabledKey = "press-sound-enabled"
    private static var customURL: URL {
        URL.applicationSupportDirectory.appending(path: "press-sound")
    }
    private static var clickURL: URL { URL.cachesDirectory.appending(path: "click.caf") }

    /// While a route guides, the app's audio lowers the music instead of
    /// mixing over it at full volume: Google's voice plays through the
    /// app's audio session and was heard over the music unlowered (build
    /// 94). An experiment: what Google does with the session is not
    /// documented, and the press sound shares it.
    var lowersMusic = false {
        didSet {
            guard lowersMusic != oldValue else { return }
            configure()
            if !lowersMusic { release() }
        }
    }

    private let log: EventLog
    private var player: AVAudioPlayer?

    init(log: EventLog) {
        self.log = log
        enabled = UserDefaults.standard.object(forKey: Self.enabledKey) as? Bool ?? true
        custom = FileManager.default.fileExists(atPath: Self.customURL.path)
        configure()
        load()
    }

    private func configure() {
        do {
            // Mixed with Spotify rather than pausing it; the "audio"
            // background mode lets it play with the phone locked.
            try AVAudioSession.sharedInstance().setCategory(
                .playback, mode: lowersMusic ? .voicePrompt : .default,
                options: lowersMusic ? [.duckOthers] : [.mixWithOthers])
        } catch {
            log.add("sound: audio session refused: \(error.localizedDescription)")
        }
    }

    /// Gives the audio back once the press sound has played, or the music
    /// would stay lowered for as long as the session is active.
    private func release() {
        guard player?.isPlaying != true else { return }
        do {
            try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        } catch {
            log.add("sound: could not give the audio back: \(error.localizedDescription)")
        }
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
        if lowersMusic {
            let length = player.duration
            Task { [weak self] in
                try? await Task.sleep(for: .seconds(length + Self.releaseMargin))
                if self?.lowersMusic == true { self?.release() }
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
