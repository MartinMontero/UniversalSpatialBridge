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
    /// A cutout waiting to be pasted (between Cut and Paste).
    @Published private(set) var pending: Segmenter.Cutout?
    private var cutMs: Int?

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
        status = paired == nil ? "Scan the QR code in the desktop app." : "Point at an object and tap Cut."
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
                status = "Paired with \(payload.name). Point at an object and tap Cut."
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
        if let e = lastError as? URLError, e.code == .timedOut {
            status = "Could not reach \(payload.name). Either Windows Firewall is blocking the desktop app (its window shows a button to fix that), or this Wi-Fi stops devices talking to each other, as hotel, hostel, café and guest networks usually do. If so, turn on this phone's hotspot, connect the computer to it, and press New code on the computer."
        } else {
            status = "Could not reach \(payload.name). Check both are on the same Wi-Fi. (\(lastError?.localizedDescription ?? ""))"
        }
    }

    func forget() {
        Keychain.delete()
        paired = nil
        lastGood = nil
        lastCutout = nil
        pending = nil
        camera.scanQR = true
        status = "Scan the QR code in the desktop app."
    }

    // MARK: cut, aim, paste

    /// Step 1, phone aimed at the object: cut it out and ask the desktop to show its
    /// pointing markers.
    func cut() async {
        guard let desktop = paired, !busy else { return }
        busy = true
        defer { busy = false }
        let started = Date()
        guard let frame = camera.currentFrame() else {
            status = "Camera not ready yet."
            return
        }
        status = "Cutting out…"
        do {
            let cutout = try await Task.detached(priority: .userInitiated) { try Segmenter.cutout(from: frame) }.value
            pending = cutout
            lastCutout = cutout.preview
            cutMs = Int(Date().timeIntervalSince(started) * 1000)
        } catch {
            status = error.localizedDescription
            UINotificationFeedbackGenerator().notificationOccurred(.warning)
            return
        }
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        status = "Now point at the spot on \(desktop.name)'s screen and tap Paste."
        let client = BridgeClient(fingerprint: desktop.fingerprint)
        if let endpoint = await reachableEndpoint(for: desktop, client: client) {
            let aim = try? await client.aimStart(host: endpoint.host, port: endpoint.port, token: desktop.token)
            if aim?.markers == false {
                status = "Tap Paste to drop it at the cursor on \(desktop.name)."
            }
        } else {
            status = "Can't find \(desktop.name) on this network. Is the desktop app running?"
        }
    }

    /// Step 2, phone aimed at the screen: send the cutout with this frame so the
    /// desktop pastes where the reticle points. `atCursor` skips the pointing.
    func paste(atCursor: Bool = false) async {
        guard let desktop = paired, let cutout = pending, !busy else { return }
        busy = true
        defer { busy = false }
        let started = Date()
        let client = BridgeClient(fingerprint: desktop.fingerprint)
        guard let endpoint = await reachableEndpoint(for: desktop, client: client) else {
            status = "Can't find \(desktop.name) on this network. Is the desktop app running?"
            UINotificationFeedbackGenerator().notificationOccurred(.error)
            return
        }
        status = "Sending to \(desktop.name)…"
        do {
            let result: BridgeClient.DropResult
            if !atCursor, let first = try await sendWithFrame(client, endpoint, desktop, cutout) {
                var r = first
                if r.needsMarkers {
                    // The desktop couldn't find its screen in the picture and has put up
                    // markers: give them a moment to appear, then send a fresh frame.
                    status = "Looking for the screen markers…"
                    try await Task.sleep(for: .milliseconds(350))
                    r = try await sendWithFrame(client, endpoint, desktop, cutout) ?? r
                }
                result = r
            } else {
                await client.aimCancel(host: endpoint.host, port: endpoint.port, token: desktop.token)
                result = try await client.drop(
                    host: endpoint.host, port: endpoint.port, token: desktop.token, png: cutout.png, captureMs: cutMs)
            }
            let total = Int(Date().timeIntervalSince(started) * 1000)
            let verb = result.result == "pasted" ? "Pasted" : "Copied"
            let place = result.located != nil ? "where you pointed" : (result.result == "pasted" ? "at the cursor" : "to the clipboard")
            status = "\(verb) \(place) on \(desktop.name) · send \(total) ms, desktop \(result.desktop_ms) ms"
            if result.needsMarkers {
                status = "Couldn't find the screen in the camera view. Keep the screen in view and try again, or tap Cursor."
                UINotificationFeedbackGenerator().notificationOccurred(.warning)
                return
            }
            if !atCursor && result.located == nil {
                status += ". Couldn't find the screen in view; keep the whole screen in the picture."
            }
            pending = nil
            UINotificationFeedbackGenerator().notificationOccurred(.success)
        } catch {
            lastGood = nil
            status = error.localizedDescription
            UINotificationFeedbackGenerator().notificationOccurred(.error)
        }
    }

    /// Sends the cutout with the current camera frame; nil if there is no frame.
    private func sendWithFrame(
        _ client: BridgeClient, _ endpoint: Endpoint, _ desktop: PairedDesktop, _ cutout: Segmenter.Cutout
    ) async throws -> BridgeClient.DropResult? {
        guard let frame = camera.currentFrame(), let jpeg = UIImage(cgImage: frame).jpegData(compressionQuality: 0.7) else {
            return nil
        }
        let centre = CGPoint(x: frame.width / 2, y: frame.height / 2)
        return try await client.dropAt(
            host: endpoint.host, port: endpoint.port, token: desktop.token, png: cutout.png,
            frame: jpeg, point: centre, captureMs: cutMs)
    }

    func discardCut() async {
        guard let desktop = paired else { return }
        pending = nil
        status = "Point at an object and tap Cut."
        if let e = lastGood {
            await BridgeClient(fingerprint: desktop.fingerprint).aimCancel(host: e.host, port: e.port, token: desktop.token)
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
