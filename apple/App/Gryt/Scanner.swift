@preconcurrency import AVFoundation
import Gryt
import LocalAuthentication
import SwiftUI

enum Camera {
    enum Answer { case yes, no, noCamera }

    static func ask(_ done: @escaping @MainActor @Sendable (Answer) -> Void) {
        let answer: @Sendable (Bool) -> Void = { ok in
            Task { @MainActor in done(!ok ? .no : AVCaptureDevice.default(for: .video) == nil ? .noCamera : .yes) }
        }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: answer(true)
        case .notDetermined: AVCaptureDevice.requestAccess(for: .video, completionHandler: answer)
        default: answer(false)
        }
    }
}

enum OwnerCheck {
    static func ask(_ reason: String, _ done: @escaping @MainActor @Sendable (Bool) -> Void) {
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else {
            let noLock = error.map { LAError.Code(rawValue: $0.code) == .passcodeNotSet } ?? false
            Task { @MainActor in done(noLock) }
            return
        }
        context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { ok, _ in
            Task { @MainActor in done(ok) }
        }
    }
}

struct ScanBox: View {
    @Environment(Shell.self) private var shell
    let prompt: String

    var body: some View {
        VStack(spacing: 8) {
            if shell.cameraBlocked {
                VStack(spacing: 12) {
                    Text(tr("Gryt can’t use the camera. Turn it on for Gryt in Settings, or type it instead."))
                        .font(Theme.font(15)).foregroundStyle(Theme.text).multilineTextAlignment(.center)
                    GrytButton(title: tr("Open Settings"), tone: .neutral) {
                        if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                    }
                }
                .padding(16).frame(maxWidth: .infinity)
                .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
            } else {
                QrScanner { shell.scanned($0) }
                    .aspectRatio(1, contentMode: .fit)
                    .background(Theme.surfaceRaised)
                    .clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
                    .accessibilityLabel(tr("Camera"))
                Text(shell.scanHint ?? prompt)
                    .font(Theme.font(14)).foregroundStyle(shell.scanHint == nil ? Theme.muted : Theme.text)
                    .multilineTextAlignment(.center).frame(maxWidth: .infinity)
                    .accessibilityIdentifier("scan-hint")
            }
            GrytButton(title: tr("Stop scanning"), tone: .ghost, wide: true) { shell.stopScan() }
        }
    }
}

struct QrScanner: UIViewRepresentable {
    let onCode: (String) -> Void

    func makeCoordinator() -> Reader { Reader(onCode) }

    func makeUIView(context: Context) -> Preview {
        let view = Preview()
        context.coordinator.start(in: view)
        return view
    }

    func updateUIView(_ view: Preview, context: Context) {}

    static func dismantleUIView(_ view: Preview, coordinator: Reader) { coordinator.stop() }

    final class Preview: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        var preview: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
    }

    final class Reader: NSObject, AVCaptureMetadataOutputObjectsDelegate {
        private let session = AVCaptureSession()
        private let queue = DispatchQueue(label: "chat.gryt.qr")
        private let onCode: (String) -> Void

        init(_ onCode: @escaping (String) -> Void) { self.onCode = onCode }

        func start(in view: Preview) {
            guard let camera = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: camera), session.canAddInput(input) else { return }
            session.addInput(input)
            let output = AVCaptureMetadataOutput()
            guard session.canAddOutput(output) else { return }
            session.addOutput(output)
            output.setMetadataObjectsDelegate(self, queue: .main)
            output.metadataObjectTypes = [.qr]
            view.preview.session = session
            view.preview.videoGravity = .resizeAspectFill
            queue.async { [session] in session.startRunning() }
        }

        func stop() {
            queue.async { [session] in session.stopRunning() }
        }

        func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection) {
            for case let code as AVMetadataMachineReadableCodeObject in objects {
                if let text = code.stringValue { onCode(text) }
            }
        }
    }
}
