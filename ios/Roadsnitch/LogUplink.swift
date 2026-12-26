import Foundation
import Network

/// Streams log lines over TCP to a receiver on another machine
/// (`tools/log-sink.py`), so a run at the bike can be watched live, over
/// Tailscale. Best effort: lines wait in a bounded queue while there is no
/// connection and go out when one comes back; lines in a write that fails
/// may be lost. The on-phone log file stays the record.
///
/// The receiver may have several addresses, tried in order, the next one
/// after a failure: Tailscale first, then the home network's, for when
/// another VPN (SideStore's WireGuard) has Tailscale off.
///
/// Plain TCP through the Network framework, which App Transport Security
/// does not cover; Tailscale encrypts the path, the home network does not.
final class LogUplink {
    /// Lines kept while disconnected; the oldest are dropped past this.
    static let queueLimit = 5000
    /// Wait before trying the addresses again, once each has failed.
    static let retryDelay: TimeInterval = 5
    /// Give up on an address that has not answered by then, so an
    /// unreachable one does not hold up the next.
    static let connectTimeout = 3

    private let endpoints: [NWEndpoint]
    /// Index into `endpoints` of the address to use.
    private var current = 0
    private var connection: NWConnection?
    private var queue: [String] = []
    private var sending = false
    private var retryScheduled = false

    /// From comma-separated "host:port" addresses, as typed in the
    /// settings (`EventLog.receiver`); nil when empty or when any
    /// address is malformed, which turns uploading off.
    init?(_ spec: String) {
        var endpoints: [NWEndpoint] = []
        for address in spec.split(separator: ",") {
            guard let endpoint = Self.endpoint(address.trimmingCharacters(in: .whitespaces)) else { return nil }
            endpoints.append(endpoint)
        }
        guard !endpoints.isEmpty else { return nil }
        self.endpoints = endpoints
    }

    private static func endpoint(_ address: String) -> NWEndpoint? {
        guard let colon = address.lastIndex(of: ":"),
              let port = NWEndpoint.Port(String(address[address.index(after: colon)...])),
              colon > address.startIndex
        else { return nil }
        return .hostPort(host: NWEndpoint.Host(String(address[..<colon])), port: port)
    }

    /// Queue a line and send what can be sent. Main queue only.
    func send(_ line: String) {
        queue.append(line)
        // Not while a batch is in flight: it is removed from the front when
        // its write completes.
        if !sending, queue.count > Self.queueLimit {
            queue.removeFirst(queue.count - Self.queueLimit)
        }
        flush()
    }

    private func flush() {
        guard let connection else {
            connect()
            return
        }
        guard connection.state == .ready, !sending, !queue.isEmpty else { return }
        let batch = queue.count
        sending = true
        let data = Data((queue.joined(separator: "\n") + "\n").utf8)
        connection.send(content: data, completion: .contentProcessed { [weak self] error in
            guard let self else { return }
            sending = false
            if error != nil {
                drop(connection)
                return
            }
            queue.removeFirst(batch)
            flush()
        })
    }

    private func connect() {
        guard connection == nil, !retryScheduled else { return }
        let tcp = NWProtocolTCP.Options()
        tcp.connectionTimeout = Self.connectTimeout
        let c = NWConnection(to: endpoints[current], using: NWParameters(tls: nil, tcp: tcp))
        c.stateUpdateHandler = { [weak self, weak c] state in
            guard let self, let c, c === connection else { return }
            switch state {
            case .ready: flush()
            // Waiting means no route (Tailscale off, no signal): retry later
            // rather than hold a connection that may never come up.
            case .waiting, .failed, .cancelled: drop(c)
            default: break
            }
        }
        connection = c
        c.start(queue: .main)
    }

    /// Give up on this connection and move to the next address: at once,
    /// or after `retryDelay` once every address has been tried.
    private func drop(_ c: NWConnection) {
        guard c === connection else { return }
        connection = nil
        sending = false
        c.cancel()
        current = (current + 1) % endpoints.count
        if current != 0 {
            if !queue.isEmpty { connect() }
            return
        }
        retryScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.retryDelay) { [weak self] in
            guard let self else { return }
            retryScheduled = false
            if !queue.isEmpty { connect() }
        }
    }
}
