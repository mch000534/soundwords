import Foundation
import MLX

@_silgen_name("mlx_metal_set_metallib_path")
private func setMetalLibrary(_ path: UnsafePointer<CChar>) -> Int32

private typealias Message = UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>

/// Runs `body`, turning any error, including MLX's own, into a string for the caller to free.
private func reporting<T>(_ failure: Message, _ body: () throws -> T) -> T? {
    do {
        return try withError { try body() }
    } catch {
        failure.pointee = strdup(String(describing: error))
        return nil
    }
}

/// Loads a model folder. `metal` is MLX's compiled Metal library.
@_cdecl("qwen_mlx_load")
public func load(
    _ folder: UnsafePointer<CChar>, _ metal: UnsafePointer<CChar>,
    _ failure: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> UnsafeMutableRawPointer? {
    reporting(failure) {
        _ = setMetalLibrary(metal)
        // Freed buffers are kept for reuse; without a limit they can grow to gigabytes.
        Memory.cacheLimit = 256 << 20
        let model = try Model(folder: URL(filePath: String(cString: folder)))
        return Unmanaged.passRetained(model).toOpaque()
    }
}

/// Returns what was said in 16 kHz mono audio, for the caller to free.
@_cdecl("qwen_mlx_transcribe")
public func transcribe(
    _ handle: UnsafeMutableRawPointer, _ samples: UnsafePointer<Float>, _ count: Int,
    _ failure: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> UnsafeMutablePointer<CChar>? {
    let model = Unmanaged<Model>.fromOpaque(handle).takeUnretainedValue()
    return reporting(failure) {
        strdup(try model.transcribe(Array(UnsafeBufferPointer(start: samples, count: count))))
    } ?? nil
}

@_cdecl("qwen_mlx_free")
public func free(_ handle: UnsafeMutableRawPointer) {
    Unmanaged<Model>.fromOpaque(handle).release()
    Memory.clearCache()
}
