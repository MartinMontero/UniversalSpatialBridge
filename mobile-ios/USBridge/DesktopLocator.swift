import Foundation
import Network

/// Finds paired desktops on the local network over Bonjour (`_usbridge._tcp`), keyed
/// by the certificate fingerprint they advertise in their TXT record.
final class DesktopLocator: @unchecked Sendable {
    static let serviceType = "_usbridge._tcp"

    private let queue = DispatchQueue(label: "usbridge.locator")
    private var browser: NWBrowser?
    private var endpoints: [String: NWEndpoint] = [:]

    func start() {
        queue.async {
            guard self.browser == nil else { return }
            let browser = NWBrowser(for: .bonjourWithTXTRecord(type: Self.serviceType, domain: nil), using: .tcp)
            browser.browseResultsChangedHandler = { [weak self] results, _ in
                guard let self else { return }
                var found: [String: NWEndpoint] = [:]
                for result in results {
                    if case let .bonjour(txt) = result.metadata, let fp = txt["fp"] {
                        found[fp] = result.endpoint
                    }
                }
                self.endpoints = found
            }
            browser.start(queue: self.queue)
            self.browser = browser
        }
    }

    /// The IPv4 address and port the desktop with this fingerprint advertises, if seen.
    func resolve(fingerprint: String, timeout: TimeInterval = 1.5) async -> (host: String, port: UInt16)? {
        let endpoint: NWEndpoint? = queue.sync { endpoints[fingerprint] }
        guard let endpoint else { return nil }

        let params = NWParameters.tcp
        if let ip = params.defaultProtocolStack.internetProtocol as? NWProtocolIP.Options {
            ip.version = .v4
        }
        let connection = NWConnection(to: endpoint, using: params)
        return await withCheckedContinuation { cont in
            let once = Once()
            connection.stateUpdateHandler = { state in
                switch state {
                case .ready:
                    var answer: (String, UInt16)?
                    if case let .hostPort(host, port)? = connection.currentPath?.remoteEndpoint,
                       case let .ipv4(addr) = host
                    {
                        answer = (addr.rawValue.map(String.init).joined(separator: "."), port.rawValue)
                    }
                    connection.cancel()
                    once.run { cont.resume(returning: answer) }
                case .failed, .cancelled:
                    once.run { cont.resume(returning: nil) }
                default:
                    break
                }
            }
            connection.start(queue: queue)
            queue.asyncAfter(deadline: .now() + timeout) {
                connection.cancel()
                once.run { cont.resume(returning: nil) }
            }
        }
    }
}

/// Runs a closure at most once, from any thread.
private final class Once: @unchecked Sendable {
    private let lock = NSLock()
    private var done = false
    func run(_ body: () -> Void) {
        lock.lock()
        defer { lock.unlock() }
        guard !done else { return }
        done = true
        body()
    }
}
