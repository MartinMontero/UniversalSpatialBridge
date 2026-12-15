import CoreGraphics
import Foundation
import Security

/// Talks to one desktop over HTTPS, trusting only the certificate whose SHA-256
/// fingerprint was in the pairing QR code.
public final class BridgeClient: NSObject, URLSessionDelegate, @unchecked Sendable {
    public let fingerprint: String
    private lazy var session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 10
        config.waitsForConnectivity = false
        return URLSession(configuration: config, delegate: self, delegateQueue: nil)
    }()

    public init(fingerprint: String) {
        self.fingerprint = fingerprint
    }

    deinit {
        session.invalidateAndCancel()
    }

    public enum ClientError: Error, Equatable, LocalizedError {
        case http(Int, String)
        case badResponse

        public var errorDescription: String? {
            switch self {
            case let .http(401, _): return "The computer no longer knows this phone. Pair again."
            case let .http(code, msg): return "The computer refused the request (\(code)): \(msg)"
            case .badResponse: return "The computer sent an unexpected answer."
            }
        }
    }

    public struct Info: Decodable, Sendable {
        public let v: Int
        public let name: String
    }

    public struct PairResult: Decodable, Sendable {
        public let device_id: String
        public let token: String
    }

    public struct Located: Decodable, Sendable {
        public let x: Int
        public let y: Int
        public let monitor: Int
        public let method: String
    }

    public struct DropResult: Decodable, Sendable {
        /// "pasted", "copied", or "need_markers": the desktop could not find the
        /// screen in the frame, has put its markers up, and wants a fresh frame.
        public let result: String
        public let desktop_ms: Int
        public let width: Int
        public let height: Int
        /// Where it was pasted, when a camera frame was sent and the screen was found in it.
        public let located: Located?

        public var needsMarkers: Bool { result == "need_markers" }
    }

    public struct AimResult: Decodable, Sendable {
        /// Markers are on screen now.
        public let markers: Bool
        /// The desktop will first look for the phone's view in a screenshot.
        public let matching: Bool?
    }

    static func baseURL(host: String, port: UInt16) -> URL {
        // IPv6 literals need brackets in URLs.
        let h = host.contains(":") ? "[\(host)]" : host
        return URL(string: "https://\(h):\(port)")!
    }

    public func info(host: String, port: UInt16, timeout: TimeInterval = 2) async throws -> Info {
        var req = URLRequest(url: Self.baseURL(host: host, port: port).appendingPathComponent("v1/info"))
        req.timeoutInterval = timeout
        return try await send(req)
    }

    public func pair(host: String, port: UInt16, code: String, deviceName: String) async throws -> PairResult {
        var req = URLRequest(url: Self.baseURL(host: host, port: port).appendingPathComponent("v1/pair"))
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try JSONEncoder().encode(["code": code, "device_name": deviceName])
        return try await send(req)
    }

    public func drop(host: String, port: UInt16, token: String, png: Data, captureMs: Int?) async throws -> DropResult {
        var req = URLRequest(url: Self.baseURL(host: host, port: port).appendingPathComponent("v1/drop"))
        req.httpMethod = "POST"
        req.setValue("image/png", forHTTPHeaderField: "Content-Type")
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        if let captureMs { req.setValue(String(captureMs), forHTTPHeaderField: "X-USB-Capture-Ms") }
        req.httpBody = png
        return try await send(req)
    }

    /// Asks the desktop to show its pointing markers (after a cut, before the paste).
    public func aimStart(host: String, port: UInt16, token: String) async throws -> AimResult {
        var req = URLRequest(url: Self.baseURL(host: host, port: port).appendingPathComponent("v1/aim/start"))
        req.httpMethod = "POST"
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        return try await send(req)
    }

    public func aimCancel(host: String, port: UInt16, token: String) async {
        var req = URLRequest(url: Self.baseURL(host: host, port: port).appendingPathComponent("v1/aim/cancel"))
        req.httpMethod = "POST"
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        _ = try? await session.data(for: req)
    }

    /// Sends the cutout with the camera frame of the screen; the desktop pastes where
    /// `point` (frame pixels; nil = centre) lands on screen.
    public func dropAt(
        host: String, port: UInt16, token: String, png: Data, frame: Data, point: CGPoint?, captureMs: Int?
    ) async throws -> DropResult {
        var parts: [(String, String, Data)] = [("cutout", "image/png", png), ("frame", "image/jpeg", frame)]
        if let point {
            parts.append(("point", "text/plain", Data("\(Int(point.x)),\(Int(point.y))".utf8)))
        }
        let (contentType, body) = Self.multipart(parts)
        var req = URLRequest(url: Self.baseURL(host: host, port: port).appendingPathComponent("v1/drop"))
        req.httpMethod = "POST"
        req.setValue(contentType, forHTTPHeaderField: "Content-Type")
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        if let captureMs { req.setValue(String(captureMs), forHTTPHeaderField: "X-USB-Capture-Ms") }
        req.httpBody = body
        return try await send(req)
    }

    static func multipart(_ parts: [(name: String, type: String, data: Data)]) -> (String, Data) {
        let boundary = "usb-\(UUID().uuidString)"
        var body = Data()
        for part in parts {
            body.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(part.name)\"\r\nContent-Type: \(part.type)\r\n\r\n".utf8))
            body.append(part.data)
            body.append(Data("\r\n".utf8))
        }
        body.append(Data("--\(boundary)--\r\n".utf8))
        return ("multipart/form-data; boundary=\(boundary)", body)
    }

    private func send<T: Decodable>(_ req: URLRequest) async throws -> T {
        let (data, response) = try await session.data(for: req)
        guard let http = response as? HTTPURLResponse else { throw ClientError.badResponse }
        guard http.statusCode == 200 else {
            let msg = (try? JSONDecoder().decode([String: String].self, from: data))?["error"] ?? ""
            throw ClientError.http(http.statusCode, msg)
        }
        do {
            return try JSONDecoder().decode(T.self, from: data)
        } catch {
            throw ClientError.badResponse
        }
    }

    // MARK: certificate pinning

    public func urlSession(
        _ session: URLSession,
        didReceive challenge: URLAuthenticationChallenge
    ) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        guard challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
              let trust = challenge.protectionSpace.serverTrust,
              let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate],
              let leaf = chain.first
        else { return (.cancelAuthenticationChallenge, nil) }
        let der = SecCertificateCopyData(leaf) as Data
        guard Fingerprint.sha256Hex(der) == fingerprint else {
            return (.cancelAuthenticationChallenge, nil)
        }
        return (.useCredential, URLCredential(trust: trust))
    }
}
