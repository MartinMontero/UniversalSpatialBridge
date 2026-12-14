import XCTest
@testable import BridgeKit

final class BridgeKitTests: XCTestCase {
    let fp = String(repeating: "ab", count: 32)

    func testParsesDesktopQR() throws {
        // Same shape the Rust desktop prints (bridge-core PairingPayload).
        let json = #"{"v":1,"name":"Desk","hosts":["192.168.1.20","10.0.0.5"],"port":47615,"fp":"\#(fp)","code":"ujmwKPiDJUTWX8GgMff0qg"}"#
        let p = try PairingPayload.parse(json)
        XCTAssertEqual(p.name, "Desk")
        XCTAssertEqual(p.hosts, ["192.168.1.20", "10.0.0.5"])
        XCTAssertEqual(p.port, 47615)
        XCTAssertEqual(p.code, "ujmwKPiDJUTWX8GgMff0qg")
    }

    func testRejectsBadQR() {
        XCTAssertThrowsError(try PairingPayload.parse("https://example.com")) {
            XCTAssertEqual($0 as? PairingPayload.ParseError, .notJSON)
        }
        let v2 = #"{"v":2,"name":"D","hosts":["1.2.3.4"],"port":1,"fp":"\#(fp)","code":"c"}"#
        XCTAssertThrowsError(try PairingPayload.parse(v2)) {
            XCTAssertEqual($0 as? PairingPayload.ParseError, .unsupportedVersion(2))
        }
        let badFp = #"{"v":1,"name":"D","hosts":["1.2.3.4"],"port":1,"fp":"XYZ","code":"c"}"#
        XCTAssertThrowsError(try PairingPayload.parse(badFp)) {
            XCTAssertEqual($0 as? PairingPayload.ParseError, .badFingerprint)
        }
        let noHosts = #"{"v":1,"name":"D","hosts":[],"port":1,"fp":"\#(fp)","code":"c"}"#
        XCTAssertThrowsError(try PairingPayload.parse(noHosts)) {
            XCTAssertEqual($0 as? PairingPayload.ParseError, .noHosts)
        }
    }

    func testFingerprintMatchesRustSide() {
        // SHA-256("abc"), the same value Rust's sha2 + hex produce.
        XCTAssertEqual(
            Fingerprint.sha256Hex(Data("abc".utf8)),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        )
        XCTAssertTrue(Fingerprint.isValid(fp))
        XCTAssertFalse(Fingerprint.isValid(fp.uppercased()))
    }

    func testIPv6URLsAreBracketed() {
        XCTAssertEqual(BridgeClient.baseURL(host: "fe80::1", port: 5).absoluteString, "https://[fe80::1]:5")
        XCTAssertEqual(BridgeClient.baseURL(host: "10.0.0.5", port: 47615).absoluteString, "https://10.0.0.5:47615")
    }

    func testPairedDesktopRoundTrips() throws {
        let d = PairedDesktop(name: "Desk", fingerprint: fp, hosts: ["10.0.0.5"], port: 47615, deviceID: "d_1", token: "t")
        let back = try JSONDecoder().decode(PairedDesktop.self, from: JSONEncoder().encode(d))
        XCTAssertEqual(d, back)
    }
}
