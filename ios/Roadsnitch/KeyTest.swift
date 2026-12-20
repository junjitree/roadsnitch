import SwiftUI

/// A test, not a feature (2026-12-20): whether the dash will send a key
/// press of our choosing straight to the phone when a handlebar button is
/// pressed, and whether any key answers a call. The official app asks for
/// this only for the two volume functions, with a keyboard usage; every
/// other combination here is a guess the dash may refuse. Needs the real
/// bike: the fake dash sends no keys.
struct KeyTestSection: View {
    @ObservedObject var dash: DashLink

    /// A handlebar button, by the function the bike sends for it.
    private struct Control: Identifiable, Hashable {
        let title: String
        let function: UInt8
        var id: UInt8 { function }
    }

    private struct Key: Identifiable, Hashable {
        let title: String
        let page: UInt8
        let usage: UInt8
        var id: String { title }
    }

    private static let buttons = [
        Control(title: "Long-press down", function: UInt8(RS_FUNCTION_VOLUME_MUTE.rawValue)),
        Control(title: "Left", function: UInt8(RS_FUNCTION_BACK.rawValue)),
        Control(title: "Right", function: UInt8(RS_FUNCTION_SELECT.rawValue)),
        Control(title: "Up", function: UInt8(RS_FUNCTION_PREVIOUS.rawValue)),
        Control(title: "Down", function: UInt8(RS_FUNCTION_NEXT.rawValue)),
    ]

    /// HID usage pages and usages, from the USB HID usage tables.
    private static let keys = [
        Key(title: "Volume up (keyboard), the official app's", page: 0x07, usage: 0x80),
        Key(title: "Volume up (consumer)", page: 0x0C, usage: 0xE9),
        Key(title: "Play/pause (consumer)", page: 0x0C, usage: 0xCD),
        Key(title: "Hook switch (telephony)", page: 0x0B, usage: 0x20),
        Key(title: "Flash (telephony)", page: 0x0B, usage: 0x21),
        Key(title: "Voice command (consumer)", page: 0x0C, usage: 0xCF),
        Key(title: "Return (keyboard)", page: 0x07, usage: 0x28),
    ]

    @State private var button = buttons[0]
    @State private var key = keys[0]

    var body: some View {
        Section("Key test (at the bike)") {
            Picker("Button", selection: $button) {
                ForEach(Self.buttons) { Text($0.title).tag($0) }
            }
            Picker("Sends", selection: $key) {
                ForEach(Self.keys) { Text($0.title).tag($0) }
            }
            Button("Make the dash send this key") {
                dash.keyTest(function: button.function, key: (key.page, key.usage))
            }
            .disabled(!dash.ready)
            Button("Back to normal for this button") {
                dash.keyTest(function: button.function, key: nil)
            }
            .disabled(!dash.ready)
            Toggle("Leave this button unclaimed", isOn: Binding(
                get: { dash.unclaimed == button.function },
                set: { dash.unclaimed = $0 ? button.function : nil }
            ))
            Text("Unclaimed applies from the next connect, until switched off: the dash is not asked for this button at all.")
                .font(.footnote)
                .foregroundStyle(.secondary)
            Text("The Log shows whether the dash accepted. Reconnecting also puts every button back.")
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }
}
