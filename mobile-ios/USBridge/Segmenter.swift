import CoreImage
import CoreVideo
import UIKit
import Vision

/// On-device cutout with Apple Vision's foreground instance mask (iOS 17+). Free,
/// built into the OS, no model files and nothing for the licence gate to check.
enum Segmenter {
    struct Cutout {
        let png: Data
        let preview: UIImage
    }

    enum SegmentError: LocalizedError {
        case noSubject, encodeFailed
        var errorDescription: String? {
            switch self {
            case .noSubject: return "No object found. Fill more of the frame with it, against a plainer background."
            case .encodeFailed: return "Could not encode the cutout."
            }
        }
    }

    private static let context = CIContext()

    /// Cuts out the object under the centre of the frame (where the reticle is). If the
    /// centre falls on background, it keeps every detected object.
    static func cutout(from image: CGImage, maxLongEdge: CGFloat = 2048) throws -> Cutout {
        let request = VNGenerateForegroundInstanceMaskRequest()
        let handler = VNImageRequestHandler(cgImage: image, orientation: .up)
        try handler.perform([request])
        guard let observation = request.results?.first, !observation.allInstances.isEmpty else {
            throw SegmentError.noSubject
        }
        let instances = centreInstance(of: observation).map { IndexSet(integer: $0) } ?? observation.allInstances
        let masked = try observation.generateMaskedImage(
            ofInstances: instances, from: handler, croppedToInstancesExtent: true)

        var output = CIImage(cvPixelBuffer: masked)
        let longEdge = max(output.extent.width, output.extent.height)
        if longEdge > maxLongEdge {
            let scale = maxLongEdge / longEdge
            output = output.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        }
        guard let srgb = CGColorSpace(name: CGColorSpace.sRGB),
              let png = context.pngRepresentation(of: output, format: .RGBA8, colorSpace: srgb),
              let cg = context.createCGImage(output, from: output.extent)
        else { throw SegmentError.encodeFailed }
        return Cutout(png: png, preview: UIImage(cgImage: cg))
    }

    /// Label of the instance at the image centre, or nil if that pixel is background.
    private static func centreInstance(of observation: VNInstanceMaskObservation) -> Int? {
        let mask = observation.instanceMask
        CVPixelBufferLockBaseAddress(mask, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(mask, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddress(mask) else { return nil }
        let w = CVPixelBufferGetWidth(mask)
        let h = CVPixelBufferGetHeight(mask)
        let rowBytes = CVPixelBufferGetBytesPerRow(mask)
        let label = base.load(fromByteOffset: (h / 2) * rowBytes + (w / 2), as: UInt8.self)
        return label == 0 ? nil : Int(label)
    }
}
