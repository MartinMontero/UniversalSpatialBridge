import BridgeKit
import SwiftUI
import UIKit

/// App state and the two flows: pairing (scan QR, redeem code) and capture
/// (grab frame, cut out on device, send to the desktop).
@MainActor
final class AppModel: ObservableObject {
    @Published private(set) var paired: PairedDesktop? = Keychain.load()
    @Published private(set) var status = ""
    @Published private(set) var busy = false
    @Published private(set) var lastCutout: UIImage?

    let camera = CameraController()
    private let locator = DesktopLocator()
    private struct Endpoint: Equatable { let host: String; let port: UInt16 }
    private var lastGood: Endpoint?
    private var pairingInFlight = false

    func start() async {
        locator.start()
        camera.onQRCode = { [weak self] text in
            Task { @MainActor in await self?.handleQRCode(text) }
        }
        camera.scanQR = paired == nil
        status = paired == nil ? "Scan the QR code in the desktop app." : "Point at an object and tap."
        do {
            try await camera.start()
        } catch {
            status = error.localizedDescription
        }
    }

    // MARK: pairing

    private func handleQRCode(_ text: String) async {
        guard paired == nil, !pairingInFlight else { return }
        let payload: PairingPayload
        do {
            payload = try PairingPayload.parse(text)
        } catch {
            status = "That QR code is not from the desktop app."
            return
        }
        pairingInFlight = true
        defer { pairingInFlight = false }
        status = "Pairing with \(payload.name)…"

        let client = BridgeClient(fingerprint: payload.fp)
        var lastError: Error?
        for host in payload.hosts {
            do {
                let result = try await client.pair(
                    host: host, port: payload.port, code: payload.code, deviceName: UIDevice.current.name)
                let desktop = PairedDesktop(
                    name: payload.name, fingerprint: payload.fp, hosts: payload.hosts, port: payload.port,
                    deviceID: result.device_id, token: result.token)
                try Keychain.save(desktop)
                paired = desktop
                lastGood = Endpoint(host: host, port: payload.port)
                camera.scanQR = false
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                status = "Paired with \(payload.name). Point at an object and tap."
                return
            } catch let error as BridgeClient.ClientError {
                // The desktop answered, so the address is right; the code was refused.
                status = error.errorDescription ?? "Pairing refused."
                if case .http(401, _) = error { status = "That code was already used or expired. Press New code on the computer." }
                return
            } catch {
                lastError = error
            }
        }
        status = "Could not reach \(payload.name). Check both are on the same Wi-Fi. (\(lastError?.localizedDescription ?? ""))"
    }

    func forget() {
        Keychain.delete()
        paired = nil
        lastGood = nil
        lastCutout = nil
        camera.scanQR = true
        status = "Scan the QR code in the desktop app."
    }

    // MARK: capture and send

    func captureAndSend() async {
        guard let desktop = paired, !busy else { return }
        busy = true
        defer { busy = false }
        let started = Date()

        guard let frame = camera.currentFrame() else {
            status = "Camera not ready yet."
            return
        }
        status = "Cutting out…"
        let cutout: Segmenter.Cutout
        do {
            cutout = try await Task.detached(priority: .userInitiated) { try Segmenter.cutout(from: frame) }.value
        } catch {
            status = error.localizedDescription
            UINotificationFeedbackGenerator().notificationOccurred(.warning)
            return
        }
        lastCutout = cutout.preview
        let phoneMs = Int(Date().timeIntervalSince(started) * 1000)

        status = "Sending to \(desktop.name)…"
        let client = BridgeClient(fingerprint: desktop.fingerprint)
        guard let endpoint = await reachableEndpoint(for: desktop, client: client) else {
            status = "Can't find \(desktop.name) on this network. Is the desktop app running?"
            UINotificationFeedbackGenerator().notificationOccurred(.error)
            return
        }
        do {
            let result = try await client.drop(
                host: endpoint.host, port: endpoint.port, token: desktop.token, png: cutout.png, captureMs: phoneMs)
            let total = Int(Date().timeIntervalSince(started) * 1000)
            let verb = result.result == "pasted" ? "Pasted" : "Copied"
            status = "\(verb) on \(desktop.name) · \(total) ms total (phone \(phoneMs), desktop \(result.desktop_ms))"
            UINotificationFeedbackGenerator().notificationOccurred(.success)
        } catch {
            lastGood = nil
            status = error.localizedDescription
            UINotificationFeedbackGenerator().notificationOccurred(.error)
        }
    }

    /// The last address that worked first (no lookup cost), then Bonjour (follows IP
    /// and port changes), then the addresses from the QR code.
    private func reachableEndpoint(for desktop: PairedDesktop, client: BridgeClient) async -> Endpoint? {
        func works(_ e: Endpoint) async -> Bool {
            (try? await client.info(host: e.host, port: e.port, timeout: 1.5)) != nil
        }
        if let e = lastGood, await works(e) { return e }
        if let found = await locator.resolve(fingerprint: desktop.fingerprint) {
            let e = Endpoint(host: found.host, port: found.port)
            if await works(e) { lastGood = e; return e }
        }
        for host in desktop.hosts {
            let e = Endpoint(host: host, port: desktop.port)
            if await works(e) { lastGood = e; return e }
        }
        return nil
    }
}
