import CryptoKit
import Foundation

/// Contents of the desktop's pairing QR code. See shared-proto/PROTOCOL.md.
public struct PairingPayload: Codable, Equatable, Sendable {
    public var v: Int
    public var name: String
    public var hosts: [String]
    public var port: UInt16
    public var fp: String
    public var code: String

    public enum ParseError: Error, Equatable {
        case notJSON
        case unsupportedVersion(Int)
        case badFingerprint
        case noHosts
    }

    public static func parse(_ text: String) throws -> PairingPayload {
        guard let data = text.data(using: .utf8),
              let p = try? JSONDecoder().decode(PairingPayload.self, from: data)
        else { throw ParseError.notJSON }
        guard p.v == 1 else { throw ParseError.unsupportedVersion(p.v) }
        guard Fingerprint.isValid(p.fp) else { throw ParseError.badFingerprint }
        guard !p.hosts.isEmpty else { throw ParseError.noHosts }
        return p
    }
}

/// What the phone remembers about a paired desktop. Stored in the Keychain.
public struct PairedDesktop: Codable, Equatable, Sendable {
    public var name: String
    public var fingerprint: String
    public var hosts: [String]
    public var port: UInt16
    public var deviceID: String
    public var token: String

    public init(name: String, fingerprint: String, hosts: [String], port: UInt16, deviceID: String, token: String) {
        self.name = name
        self.fingerprint = fingerprint
        self.hosts = hosts
        self.port = port
        self.deviceID = deviceID
        self.token = token
    }
}

public enum Fingerprint {
    /// SHA-256 of the certificate's DER bytes as 64 lowercase hex characters.
    public static func sha256Hex(_ der: Data) -> String {
        SHA256.hash(data: der).map { String(format: "%02x", $0) }.joined()
    }

    public static func isValid(_ fp: String) -> Bool {
        fp.count == 64 && fp.allSatisfy { ("0"..."9").contains($0) || ("a"..."f").contains($0) }
    }
}
