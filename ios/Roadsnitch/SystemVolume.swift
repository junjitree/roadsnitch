import MediaPlayer
import SwiftUI

/// Media volume for handlebar presses. iOS gives apps no volume API; the
/// known workaround is to move the slider inside an `MPVolumeView`. Apple does
/// not document that it works, and nothing promises it keeps working.
@MainActor
final class SystemVolume {
    /// One step of the phone's own volume buttons, which take 16 steps from
    /// silent to full (commonly reported, not documented).
    private static let step: Float = 1.0 / 16

    let view = MPVolumeView(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
    private let log: EventLog

    init(log: EventLog) {
        self.log = log
    }

    func up() { change(by: Self.step) }
    func down() { change(by: -Self.step) }

    private func change(by delta: Float) {
        guard let slider = view.subviews.compactMap({ $0 as? UISlider }).first else {
            log.add("volume: no slider in MPVolumeView; this iOS does not allow the workaround")
            return
        }
        let value = min(max(slider.value + delta, 0), 1)
        slider.setValue(value, animated: false)
        slider.sendActions(for: .valueChanged)
        log.add("volume: \(Int((value * 100).rounded())) %")
    }
}

/// Puts the volume view in the window, where its slider works. Nearly
/// transparent rather than hidden: reportedly iOS shows its own volume
/// indicator when the view is hidden (unverified here).
struct SystemVolumeHost: UIViewRepresentable {
    let volume: SystemVolume

    func makeUIView(context: Context) -> MPVolumeView { volume.view }
    func updateUIView(_ uiView: MPVolumeView, context: Context) {}
}
