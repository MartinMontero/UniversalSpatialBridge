import SwiftUI

struct ContentView: View {
    @StateObject private var model = AppModel()

    var body: some View {
        ZStack {
            CameraPreview(session: model.camera.session)
                .ignoresSafeArea()

            if model.paired == nil {
                pairingOverlay
            } else {
                captureOverlay
            }
        }
        .preferredColorScheme(.dark)
        .task { await model.start() }
    }

    private var pairingOverlay: some View {
        VStack(spacing: 16) {
            Spacer()
            RoundedRectangle(cornerRadius: 24)
                .strokeBorder(.white.opacity(0.9), style: StrokeStyle(lineWidth: 3, dash: [14, 10]))
                .frame(width: 250, height: 250)
            Spacer()
            statusText
            Text("Open UniversalSpatialBridge on your computer and point the camera at its QR code.")
                .font(.footnote)
                .multilineTextAlignment(.center)
                .foregroundStyle(.white.opacity(0.8))
                .padding(.horizontal, 32)
                .padding(.bottom, 32)
        }
    }

    private var captureOverlay: some View {
        VStack {
            HStack {
                Label(model.paired?.name ?? "", systemImage: "desktopcomputer")
                    .font(.subheadline.weight(.semibold))
                    .padding(.horizontal, 12).padding(.vertical, 6)
                    .background(.ultraThinMaterial, in: Capsule())
                Spacer()
                Menu {
                    Button("Forget this computer", role: .destructive) { model.forget() }
                } label: {
                    Image(systemName: "ellipsis.circle").font(.title2)
                }
            }
            .padding()

            Spacer()
            // Reticle: the object under it is the one that gets cut out.
            Circle()
                .strokeBorder(.white, lineWidth: 2)
                .frame(width: 44, height: 44)
                .overlay(Circle().fill(.white).frame(width: 6, height: 6))
            Spacer()

            statusText
            HStack(alignment: .center) {
                thumbnail.frame(width: 64, height: 64)
                Spacer()
                Button {
                    Task { await model.captureAndSend() }
                } label: {
                    ZStack {
                        Circle().fill(.white).frame(width: 74, height: 74)
                        Circle().strokeBorder(.black.opacity(0.2), lineWidth: 2).frame(width: 64, height: 64)
                        if model.busy { ProgressView().tint(.black) }
                    }
                }
                .disabled(model.busy)
                .accessibilityLabel("Cut out and send")
                Spacer()
                Color.clear.frame(width: 64, height: 64)
            }
            .padding(.horizontal, 28)
            .padding(.bottom, 24)
        }
    }

    @ViewBuilder private var thumbnail: some View {
        if let image = model.lastCutout {
            Image(uiImage: image)
                .resizable()
                .scaledToFit()
                .padding(4)
                .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 10))
        } else {
            Color.clear
        }
    }

    private var statusText: some View {
        Text(model.status)
            .font(.callout)
            .multilineTextAlignment(.center)
            .padding(.horizontal, 14).padding(.vertical, 8)
            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 12))
            .padding(.horizontal, 20)
            .opacity(model.status.isEmpty ? 0 : 1)
    }
}
