import AVFoundation
import Foundation
import Speech

public typealias SpeechCallback = @convention(c) (UnsafeMutableRawPointer?, Int32, UnsafePointer<CChar>?) -> Void

private enum Event: Int32 {
    case partial = 0
    case final = 1
    case installing = 2
    case ready = 3
    case error = 4
    case closed = 5
}

/// Downloads the speech model of a language unless it is there. macOS lets an app hold on to only a few
/// languages, so one that is not needed now makes way.
func installModel(for transcriber: DictationTranscriber, locale: Locale, installing: () -> Void) async throws {
    let wanted = locale.identifier(.bcp47)
    let reserved = await AssetInventory.reservedLocales
    if reserved.count >= AssetInventory.maximumReservedLocales,
        !reserved.contains(where: { $0.identifier(.bcp47) == wanted }), let other = reserved.first
    {
        await AssetInventory.release(reservedLocale: other)
    }
    let installed = await DictationTranscriber.installedLocales.map { $0.identifier(.bcp47) }
    guard !installed.contains(wanted),
        let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber])
    else { return }
    installing()
    try await request.downloadAndInstall()
}

private final class Session: @unchecked Sendable {
    private static let format = AVAudioFormat(
        commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)!

    private let context: UnsafeMutableRawPointer?
    private let callback: SpeechCallback
    private let locale: Locale
    private let input: AsyncStream<AnalyzerInput>
    private let feed: AsyncStream<AnalyzerInput>.Continuation
    private let transcriber: DictationTranscriber
    private let analyzer: SpeechAnalyzer
    private var task: Task<Void, Never>?

    init(locale: Locale, context: UnsafeMutableRawPointer?, callback: @escaping SpeechCallback) {
        self.locale = locale
        self.context = context
        self.callback = callback
        (input, feed) = AsyncStream.makeStream()
        transcriber = DictationTranscriber(
            locale: locale,
            contentHints: [],
            transcriptionOptions: [.punctuation],
            reportingOptions: [.volatileResults, .frequentFinalization],
            attributeOptions: [])
        analyzer = SpeechAnalyzer(modules: [transcriber])
    }

    func begin() {
        task = Task {
            do {
                try await installModel(for: transcriber, locale: locale) { emit(.installing) }
                try await analyzer.start(inputSequence: input)
                emit(.ready)
                for try await result in transcriber.results {
                    emit(result.isFinal ? .final : .partial, String(result.text.characters))
                }
            } catch is CancellationError {
            } catch {
                emit(.error, error.localizedDescription)
            }
            // Rust frees the callback context on this event, so it must be the last one.
            emit(.closed)
        }
    }

    func push(_ samples: UnsafePointer<Int16>, count: Int) {
        let frames = AVAudioFrameCount(count)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: Self.format, frameCapacity: frames) else { return }
        buffer.frameLength = frames
        buffer.int16ChannelData![0].update(from: samples, count: count)
        feed.yield(AnalyzerInput(buffer: buffer))
    }

    func finalize() {
        Task { try? await analyzer.finalize(through: nil) }
    }

    func stop() {
        feed.finish()
        Task {
            do {
                try await analyzer.finalizeAndFinishThroughEndOfInput()
            } catch {
                await analyzer.cancelAndFinishNow()
            }
            task?.cancel()
        }
    }

    private func emit(_ event: Event, _ text: String = "") {
        text.withCString { callback(context, event.rawValue, $0) }
    }
}

@_cdecl("apple_speech_start")
public func appleSpeechStart(
    _ locale: UnsafePointer<CChar>, _ context: UnsafeMutableRawPointer?, _ callback: @escaping SpeechCallback
) -> UnsafeMutableRawPointer {
    let session = Session(locale: Locale(identifier: String(cString: locale)), context: context, callback: callback)
    session.begin()
    return Unmanaged.passRetained(session).toOpaque()
}

@_cdecl("apple_speech_push")
public func appleSpeechPush(_ handle: UnsafeMutableRawPointer, _ samples: UnsafePointer<Int16>, _ count: Int) {
    Unmanaged<Session>.fromOpaque(handle).takeUnretainedValue().push(samples, count: count)
}

@_cdecl("apple_speech_finalize")
public func appleSpeechFinalize(_ handle: UnsafeMutableRawPointer) {
    Unmanaged<Session>.fromOpaque(handle).takeUnretainedValue().finalize()
}

/// Consumes the handle; results already in flight still arrive before `closed`.
@_cdecl("apple_speech_stop")
public func appleSpeechStop(_ handle: UnsafeMutableRawPointer) {
    Unmanaged<Session>.fromOpaque(handle).takeRetainedValue().stop()
}

/// Blocks until the user has answered the permission prompt, so never call it on the main thread.
@_cdecl("microphone_access")
public func microphoneAccess() -> Bool {
    if AVCaptureDevice.authorizationStatus(for: .audio) == .authorized { return true }
    let answered = DispatchSemaphore(value: 0)
    nonisolated(unsafe) var granted = false
    AVCaptureDevice.requestAccess(for: .audio) {
        granted = $0
        answered.signal()
    }
    answered.wait()
    return granted
}
