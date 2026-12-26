import AVFoundation
import AudioToolbox

/// A short sound on each handlebar press, mixed over the music. The default
/// is a click made here; the rider can import their own file, which stays in
/// the app's storage on the phone.
///
/// Played through iOS's system sound service and not the app's audio session.
/// Google's guidance shares that session and sets it to lower other audio, so
/// a click played there made the music quiet for about ten seconds. A system
/// sound follows the ringer volume, which the app cannot set, so the copy
/// played is made louder.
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
    /// Imported files above this size are refused: a press sound is short.
    private static let importLimit = 1_000_000

    /// The longest sound the system sound service plays, in seconds
    /// (Apple's limit).
    private static let systemSoundLimit = 30.0
    /// How hard the system copy is pushed into full level: above 1 the quiet
    /// parts come up too, at the price of some distortion.
    private static let systemDrive: Float = 4

    private static let enabledKey = "press-sound-enabled"
    private static var customURL: URL {
        URL.applicationSupportDirectory.appending(path: "press-sound")
    }
    /// An import on trial, until it is known to convert.
    private static var candidateURL: URL { URL.cachesDirectory.appending(path: "press-sound-candidate") }
    private static var clickURL: URL { URL.cachesDirectory.appending(path: "click.caf") }
    /// The sound in use, in a form the system sound service takes.
    private static var systemURL: URL { URL.cachesDirectory.appending(path: "press-system.caf") }

    private let log: EventLog
    /// The sound in use; nil when it could not be made.
    private var systemSound: SystemSoundID?

    init(log: EventLog) {
        self.log = log
        enabled = UserDefaults.standard.object(forKey: Self.enabledKey) as? Bool ?? true
        custom = FileManager.default.fileExists(atPath: Self.customURL.path)
        do {
            // For Google's guidance, which plays through this session: mixed
            // with Spotify rather than pausing it.
            try AVAudioSession.sharedInstance().setCategory(.playback, options: [.mixWithOthers])
        } catch {
            log.add("sound: audio session refused: \(error.localizedDescription)")
        }
        load()
    }

    func play() {
        guard enabled, let systemSound else { return }
        AudioServicesPlaySystemSound(systemSound)
    }

    /// Copies a file picked in Files into the app, if it converts.
    func importSound(from url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do {
            let data = try Data(contentsOf: url)
            guard data.count <= Self.importLimit else {
                log.add("sound: \(url.lastPathComponent) is \(data.count) bytes; the limit is \(Self.importLimit)")
                return
            }
            try data.write(to: Self.candidateURL, options: .atomic)
            _ = try Self.writeSystemCopy(of: Self.candidateURL, to: Self.systemURL)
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

    /// Registers the sound in use with the system sound service.
    private func load() {
        if let systemSound {
            AudioServicesDisposeSystemSoundID(systemSound)
            self.systemSound = nil
        }
        do {
            if !custom, !FileManager.default.fileExists(atPath: Self.clickURL.path) {
                try Self.writeClick(to: Self.clickURL)
            }
            let peak = try Self.writeSystemCopy(of: custom ? Self.customURL : Self.clickURL, to: Self.systemURL)
            var id: SystemSoundID = 0
            let status = AudioServicesCreateSystemSoundID(Self.systemURL as CFURL, &id)
            guard status == kAudioServicesNoError else {
                log.add("sound: refused by the system sound service (\(status))")
                return
            }
            systemSound = id
            log.add("sound: ready; the original peaks at \(Int(peak * 100))%")
        } catch {
            log.add("sound: could not load: \(error.localizedDescription)")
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
            samples[i] = Float(sin(2 * .pi * clickPitch * t) * exp(-t / clickFade))
        }
        // The file is finished when it goes out of scope here.
        let file = try AVAudioFile(forWriting: url, settings: format.settings)
        try file.write(from: buffer)
    }
}
