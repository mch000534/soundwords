import AVFoundation
import Foundation

/// Why a file cannot be opened; Rust words it for the user.
private enum Problem: Int32 {
    case unreadable = 1
    case noAudio = 2
    case protected = 3
}

/// The sound of an audio or video file as 16 kHz mono, in step with the file's own clock.
private final class MediaFile {
    static let rate = 16_000.0
    let duration: Double
    private let reader: AVAssetReader
    private let output: AVAssetReaderTrackOutput
    /// Samples handed out so far, and those still to be.
    private var delivered = 0
    private var pending: [Float] = []
    /// Silence that comes after those, which can be hours, and the sound after that.
    private var silence = 0
    private var held: [Float] = []
    /// Keeps macOS from slowing the app down, or going to sleep, while it works through the file.
    private let activity = ProcessInfo.processInfo.beginActivity(
        options: .userInitiated, reason: "Transcribing a file")

    init(_ asset: AVURLAsset, _ track: AVAssetTrack, duration: Double) throws {
        self.duration = duration
        reader = try AVAssetReader(asset: asset)
        output = AVAssetReaderTrackOutput(
            track: track,
            outputSettings: [
                AVFormatIDKey: kAudioFormatLinearPCM,
                AVSampleRateKey: Self.rate,
                AVNumberOfChannelsKey: 1,
                AVLinearPCMBitDepthKey: 32,
                AVLinearPCMIsFloatKey: true,
                AVLinearPCMIsBigEndianKey: false,
                AVLinearPCMIsNonInterleaved: false,
            ])
        output.alwaysCopiesSampleData = false
        reader.add(output)
        guard reader.startReading() else { throw reader.error ?? CocoaError(.fileReadCorruptFile) }
    }

    deinit {
        reader.cancelReading()
        ProcessInfo.processInfo.endActivity(activity)
    }

    /// Returns 0 at the end.
    func read(into samples: UnsafeMutablePointer<Float>, capacity: Int) throws -> Int {
        while pending.count < capacity {
            if silence > 0 {
                let count = min(silence, capacity - pending.count)
                pending.append(contentsOf: repeatElement(0, count: count))
                silence -= count
            } else if !held.isEmpty {
                pending.append(contentsOf: held)
                held = []
            } else if let buffer = output.copyNextSampleBuffer() {
                try append(buffer)
            } else {
                break
            }
        }
        if reader.status == .failed { throw reader.error ?? CocoaError(.fileReadCorruptFile) }
        let count = min(capacity, pending.count)
        pending.withUnsafeBufferPointer {
            if count > 0 { samples.update(from: $0.baseAddress!, count: count) }
        }
        pending.removeFirst(count)
        delivered += count
        return count
    }

    private func append(_ buffer: CMSampleBuffer) throws {
        guard let block = CMSampleBufferGetDataBuffer(buffer) else { return }
        // The sound of a video can start late or have gaps, which subtitles must not close.
        let start = CMSampleBufferGetPresentationTimeStamp(buffer).seconds
        // A damaged file can claim anything, and what does not fit an `Int` would end the app.
        if start.isFinite, duration.isFinite, let due = Int(exactly: (min(start, duration) * Self.rate).rounded(.down)) {
            let missing = due - delivered - pending.count
            if missing > Int(Self.rate / 20) { silence = missing }
        }
        let bytes = CMBlockBufferGetDataLength(block)
        var chunk = [Float](repeating: 0, count: bytes / MemoryLayout<Float>.size)
        let status = chunk.withUnsafeMutableBytes {
            CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: $0.count, destination: $0.baseAddress!)
        }
        guard status == noErr else { throw CocoaError(.fileReadCorruptFile) }
        held = chunk
    }
}

/// Carries the outcome out of a task that the caller waits for.
private final class Outcome: @unchecked Sendable {
    var file: MediaFile?
    var problem = Problem.unreadable
    var reason = ""
}

private func open(_ path: String) async -> Outcome {
    let outcome = Outcome()
    let asset = AVURLAsset(
        url: URL(fileURLWithPath: path), options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
    do {
        let (protected, duration) = try await asset.load(.hasProtectedContent, .duration)
        guard !protected else {
            outcome.problem = .protected
            return outcome
        }
        guard let track = try await asset.loadTracks(withMediaType: .audio).first else {
            outcome.problem = .noAudio
            return outcome
        }
        outcome.file = try MediaFile(asset, track, duration: duration.seconds)
    } catch {
        outcome.reason = error.localizedDescription
    }
    return outcome
}

/// Blocks, so never call it on the main thread. On failure, returns null and sets `problem` and `reason`,
/// which the caller frees.
@_cdecl("media_open")
public func mediaOpen(
    _ path: UnsafePointer<CChar>, _ duration: UnsafeMutablePointer<Double>, _ problem: UnsafeMutablePointer<Int32>,
    _ reason: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> UnsafeMutableRawPointer? {
    let path = String(cString: path)
    let done = DispatchSemaphore(value: 0)
    nonisolated(unsafe) var outcome = Outcome()
    Task.detached {
        outcome = await open(path)
        done.signal()
    }
    done.wait()
    guard let file = outcome.file else {
        problem.pointee = outcome.problem.rawValue
        reason.pointee = strdup(outcome.reason)
        return nil
    }
    duration.pointee = file.duration
    return Unmanaged.passRetained(file).toOpaque()
}

/// Returns how many samples it has written, 0 at the end, or -1 if the file is damaged.
@_cdecl("media_read")
public func mediaRead(
    _ handle: UnsafeMutableRawPointer, _ samples: UnsafeMutablePointer<Float>, _ capacity: Int,
    _ reason: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> Int {
    autoreleasepool {
        do {
            return try Unmanaged<MediaFile>.fromOpaque(handle).takeUnretainedValue()
                .read(into: samples, capacity: capacity)
        } catch {
            reason.pointee = strdup(error.localizedDescription)
            return -1
        }
    }
}

@_cdecl("media_close")
public func mediaClose(_ handle: UnsafeMutableRawPointer) {
    Unmanaged<MediaFile>.fromOpaque(handle).release()
}
