import XCTest
@testable import BridgeKit

/// Runs the Swift client against the real Rust desktop bridge. CI starts
/// `usb-headless` and passes its pairing QR payload in USB_E2E_QR; without it the
/// test is skipped.
final class LiveDesktopTests: XCTestCase {
    func testPairAndDropAgainstRustDesktop() async throws {
        guard let qr = ProcessInfo.processInfo.environment["USB_E2E_QR"], !qr.isEmpty else {
            throw XCTSkip("USB_E2E_QR not set")
        }
        let payload = try PairingPayload.parse(qr)
        let host = "127.0.0.1"

        // A client pinned to the wrong certificate must not get through.
        let impostor = BridgeClient(fingerprint: String(repeating: "0", count: 64))
        do {
            _ = try await impostor.info(host: host, port: payload.port)
            XCTFail("connected despite a wrong certificate pin")
        } catch {}

        let client = BridgeClient(fingerprint: payload.fp)
        let info = try await client.info(host: host, port: payload.port)
        XCTAssertEqual(info.name, payload.name)

        let paired = try await client.pair(host: host, port: payload.port, code: payload.code, deviceName: "Swift test")
        XCTAssertFalse(paired.token.isEmpty)

        // The code is single use.
        do {
            _ = try await client.pair(host: host, port: payload.port, code: payload.code, deviceName: "again")
            XCTFail("pairing code was accepted twice")
        } catch let BridgeClient.ClientError.http(code, _) {
            XCTAssertEqual(code, 401)
        }

        let png = try XCTUnwrap(Data(base64Encoded: Self.tinyRGBAPNG))
        let result = try await client.drop(host: host, port: payload.port, token: paired.token, png: png, captureMs: 123)
        XCTAssertEqual(result.width, 2)
        XCTAssertEqual(result.height, 2)
        XCTAssertTrue(["pasted", "copied"].contains(result.result))

        // Aim + drop with a camera frame. The headless bridge has no marker overlay, so
        // it reports markers: false and pastes at the cursor without a location.
        let aim = try await client.aimStart(host: host, port: payload.port, token: paired.token)
        XCTAssertFalse(aim.markers)
        XCTAssertNotEqual(aim.matching, true)
        let atPoint = try await client.dropAt(
            host: host, port: payload.port, token: paired.token, png: png, frame: png,
            point: CGPoint(x: 1, y: 1), captureMs: 50)
        XCTAssertEqual(atPoint.width, 2)
        XCTAssertNil(atPoint.located)
        XCTAssertFalse(atPoint.needsMarkers)
        await client.aimCancel(host: host, port: payload.port, token: paired.token)

        do {
            _ = try await client.drop(host: host, port: payload.port, token: "wrong", png: png, captureMs: nil)
            XCTFail("unknown token was accepted")
        } catch let BridgeClient.ClientError.http(code, _) {
            XCTAssertEqual(code, 401)
        }
    }

    /// 2x2 RGBA PNG: red, transparent, green, half-transparent blue.
    static let tinyRGBAPNG =
        "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFElEQVR4nGP4z8AARCDwH8T43wAALWUFfEMHH90AAAAASUVORK5CYII="
}
