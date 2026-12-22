import AVFAudio

/// Where the phone's sound goes, as iOS reports it. Read only: the audio
/// session is left as it is.
enum AudioOutput {
    /// The phone's own speakers.
    private static let builtIn: [AVAudioSession.Port] = [.builtInSpeaker, .builtInReceiver]

    /// Sound goes somewhere other than the phone's own speakers: earphones,
    /// a helmet headset, anything paired or plugged in.
    static var headphones: Bool {
        let outputs = AVAudioSession.sharedInstance().currentRoute.outputs
        return !outputs.isEmpty && !outputs.contains { builtIn.contains($0.portType) }
    }

    /// Another app's audio plays now.
    static var audible: Bool { AVAudioSession.sharedInstance().isOtherAudioPlaying }

    /// The outputs by name, for the log.
    static var names: String {
        AVAudioSession.sharedInstance().currentRoute.outputs.map(\.portName).joined(separator: ", ")
    }
}
