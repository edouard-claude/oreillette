import Foundation
import FluidAudio

// Called serially by a Rust worker. Never block the main queue.
private var manager: AsrManager?
private final class Response: @unchecked Sendable {
    var value = ""
    let done = DispatchSemaphore(value: 0)
}

@_cdecl("recognize")
public func recognize(_ path: UnsafePointer<CChar>, _ samples: UnsafePointer<Float>, _ length: Int) -> UnsafeMutablePointer<CChar>? {
    let root = URL(fileURLWithPath: String(cString: path))
    let input = Array(UnsafeBufferPointer(start: samples, count: length))
    let response = Response()
    Task.detached {
        defer { response.done.signal() }
        do {
            let asr: AsrManager
            if let existing = manager {
                asr = existing
            } else {
                let models = try AsrModels.loadLocal(from: root, version: .v3)
                asr = AsrManager()
                try await asr.loadModels(models)
                manager = asr
            }
            var state = try TdtDecoderState()
            response.value = try await asr.transcribe(input, decoderState: &state).text
        } catch {
            response.value = "ERROR: \(error)"
        }
    }
    response.done.wait()
    return strdup(response.value)
}
