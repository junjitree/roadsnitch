import AVFoundation
import AudioToolbox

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
    /// Play through iOS's system sound service and not the app's audio
    /// session, which is shared with Google's guidance: a sound played
    /// there cannot lower the music. A trial, as Honda's app does it on
    /// Android (sound effects that never ask for audio focus). It follows
    /// the ringer volume, which the app cannot set, so the copy it plays is
    /// made louder. Not yet known: whether it is heard with the phone locked.
    @Published var system: Bool {
        didSet {
            UserDefaults.standard.set(system, forKey: Self.systemKey)
            load()
        }
    }

    /// The default click: a tone that fades out fast.
    private static let sampleRate = 44_100.0
    private static let clickLength = 0.04
    private static let clickPitch = 1_800.0
    /// Time for the click to fall to about a third of its level.
    private static let clickFade = 0.008
    private static let clickLevel = 0.6
    /// Imported files above this size are refused: a press sound is short.
    private static let importLimit = 1_000_000

    /// The longest sound the system sound service plays, in seconds
    /// (Apple's limit).
    private static let systemSoundLimit = 30.0
    /// How hard the system copy is pushed into full level: above 1 the quiet
    /// parts come up too, at the price of some distortion.
    private static let systemDrive: Float = 4

    private static let enabledKey = "press-sound-enabled"
    private static let systemKey = "press-sound-system"
    private static var customURL: URL {
        URL.applicationSupportDirectory.appending(path: "press-sound")
    }
    private static var clickURL: URL { URL.cachesDirectory.appending(path: "click.caf") }
    /// The sound in use, in a form the system sound service takes.
    private static var systemURL: URL { URL.cachesDirectory.appending(path: "press-system.caf") }

    /// Wait past the sound's end before giving the audio session up.
    private static let releaseMargin = 0.1

    private let log: EventLog
    private var player: AVAudioPlayer?
    /// The sound as a system sound, when `system` is on and it could be made.
    private var systemSound: SystemSoundID?
    /// Gives the audio session up after a sound played while it ducks.
    private var release: Task<Void, Never>?
    /// The session was last seen set to lower other audio; for the log.
    private var ducking = false

    init(log: EventLog) {
        self.log = log
        enabled = UserDefaults.standard.object(forKey: Self.enabledKey) as? Bool ?? true
        system = UserDefaults.standard.bool(forKey: Self.systemKey)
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
        guard enabled else { return }
        if let systemSound {
            AudioServicesPlaySystemSound(systemSound)
            return
        }
        guard let player else { return }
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
        if let systemSound {
            AudioServicesDisposeSystemSoundID(systemSound)
            self.systemSound = nil
        }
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
        if system { loadSystemSound() }
    }

    /// Registers the sound in use with the system sound service. Without
    /// it, `play` falls back to the player.
    private func loadSystemSound() {
        do {
            let peak = try Self.writeSystemCopy(of: custom ? Self.customURL : Self.clickURL, to: Self.systemURL)
            var id: SystemSoundID = 0
            let status = AudioServicesCreateSystemSoundID(Self.systemURL as CFURL, &id)
            guard status == kAudioServicesNoError else {
                log.add("sound: not taken as a system sound (\(status)); using the player")
                return
            }
            systemSound = id
            log.add("sound: played as a system sound; made louder, the original peaks at \(Int(peak * 100))%")
        } catch {
            log.add("sound: no system sound, using the player: \(error.localizedDescription)")
        }
    }

    /// Writes `source`, made louder, as 16-bit PCM in a CAF file, which the
    /// system sound service plays; it does not take compressed files such as
    /// MP3. Returns the loudest level in `source`, where 1 is full level.
    private static func writeSystemCopy(of source: URL, to destination: URL) throws -> Float {
        let input = try AVAudioFile(forReading: source)
        let format = input.processingFormat
        guard Double(input.length) / format.sampleRate <= systemSoundLimit,
            let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(input.length))
        else { throw CocoaError(.fileReadTooLarge) }
        try input.read(into: buffer)
        let peak = try makeLouder(buffer)
        // The file is finished when it goes out of scope here.
        let output = try AVAudioFile(
            forWriting: destination,
            settings: [
                AVFormatIDKey: kAudioFormatLinearPCM,
                AVSampleRateKey: format.sampleRate,
                AVNumberOfChannelsKey: format.channelCount,
                AVLinearPCMBitDepthKey: 16,
                AVLinearPCMIsFloatKey: false,
                AVLinearPCMIsBigEndianKey: false,
            ])
        try output.write(from: buffer)
        return peak
    }

    /// Brings the loudest point to full level and the rest up with it,
    /// rounding peaks off (tanh) rather than cutting them. Returns the
    /// loudest level before.
    private static func makeLouder(_ buffer: AVAudioPCMBuffer) throws -> Float {
        guard let channels = buffer.floatChannelData else { throw CocoaError(.featureUnsupported) }
        let samples = (0..<Int(buffer.format.channelCount)).map {
            UnsafeMutableBufferPointer(start: channels[$0], count: Int(buffer.frameLength))
        }
        let peak = samples.joined().reduce(Float(0)) { max($0, abs($1)) }
        guard peak > 0 else { return peak }
        for channel in samples {
            for i in channel.indices {
                channel[i] = tanh(channel[i] / peak * systemDrive) / tanh(systemDrive)
            }
        }
        return peak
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
