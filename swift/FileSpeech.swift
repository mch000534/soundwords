import AVFoundation
import Foundation
import NaturalLanguage
import Speech

public typealias FileSpeechCallback =
    @convention(c) (UnsafeMutableRawPointer?, Int32, UnsafePointer<CChar>?, Double, Double) -> Void

private enum Event: Int32 {
    case word = 0
    case installing = 1
    case ready = 2
    case error = 3
    case closed = 4
}

/// The audio on its way to the recognizer, in the order it was pushed.
private final class Queue: @unchecked Sendable {
    /// Buffers that may wait, so that a long file is not read into memory at once.
    private static let limit = 30
    private let lock = NSLock()
    private var waiting = 0
    private let stream: AsyncStream<AnalyzerInput>
    private let feed: AsyncStream<AnalyzerInput>.Continuation

    init() {
        (stream, feed) = AsyncStream.makeStream()
    }

    func push(_ input: AnalyzerInput) -> Bool {
        let full = lock.withLock {
            if waiting >= Self.limit { return true }
            waiting += 1
            return false
        }
        if !full { feed.yield(input) }
        return !full
    }

    func finish() {
        feed.finish()
    }

    /// For the one recognizer that reads it.
    func inputs() -> AsyncMapSequence<AsyncStream<AnalyzerInput>, AnalyzerInput> {
        stream.map { [self] input in
            lock.withLock { waiting -= 1 }
            return input
        }
    }
}

/// Recognizes a whole file as fast as it can, and tells when each word was said.
private final class FileSession: @unchecked Sendable {
    private static let format = AVAudioFormat(
        commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)!
    /// The one captions need. The others are given back, as macOS lets an app keep only a few.
    private static let kept = "zh-HK"

    private let context: UnsafeMutableRawPointer?
    private let callback: FileSpeechCallback
    private let locale: Locale
    private let queue = Queue()
    private let transcriber: DictationTranscriber
    private let analyzer: SpeechAnalyzer
    private var task: Task<Void, Never>?

    init(locale: Locale, context: UnsafeMutableRawPointer?, callback: @escaping FileSpeechCallback) {
        self.locale = locale
        self.context = context
        self.callback = callback
        transcriber = DictationTranscriber(
            locale: locale,
            contentHints: [],
            transcriptionOptions: [.punctuation],
            reportingOptions: [],
            attributeOptions: [.audioTimeRange])
        analyzer = SpeechAnalyzer(modules: [transcriber])
    }

    func begin() {
        task = Task {
            do {
                try await installModelIfNeeded()
                try await analyzer.start(inputSequence: queue.inputs())
                emit(.ready)
                for try await result in transcriber.results where result.isFinal {
                    var end = result.range.start.seconds
                    for run in result.text.runs {
                        let range = run.audioTimeRange
                        let start = range?.start.seconds ?? end
                        end = range?.end.seconds ?? end
                        emit(.word, String(result.text[run.range].characters), start, end)
                    }
                }
            } catch is CancellationError {
            } catch {
                emit(.error, error.localizedDescription)
            }
            if locale.identifier(.bcp47) != Self.kept {
                _ = await AssetInventory.release(reservedLocale: locale)
            }
            // Rust frees the callback context on this event, so it must be the last one.
            emit(.closed)
        }
    }

    func push(_ samples: UnsafePointer<Int16>, count: Int) -> Bool {
        let frames = AVAudioFrameCount(count)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: Self.format, frameCapacity: frames) else { return false }
        buffer.frameLength = frames
        buffer.int16ChannelData![0].update(from: samples, count: count)
        return queue.push(AnalyzerInput(buffer: buffer))
    }

    func finish() {
        queue.finish()
        Task {
            do {
                try await analyzer.finalizeAndFinishThroughEndOfInput()
            } catch {
                await analyzer.cancelAndFinishNow()
            }
        }
    }

    func cancel() {
        queue.finish()
        task?.cancel()
        Task { await analyzer.cancelAndFinishNow() }
    }

    private func installModelIfNeeded() async throws {
        let installed = await DictationTranscriber.installedLocales.map { $0.identifier(.bcp47) }
        guard !installed.contains(locale.identifier(.bcp47)),
            let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber])
        else { return }
        emit(.installing)
        try await request.downloadAndInstall()
    }

    private func emit(_ event: Event, _ text: String = "", _ start: Double = 0, _ end: Double = 0) {
        text.withCString { callback(context, event.rawValue, $0, start, end) }
    }
}

@_cdecl("file_speech_start")
public func fileSpeechStart(
    _ locale: UnsafePointer<CChar>, _ context: UnsafeMutableRawPointer?, _ callback: @escaping FileSpeechCallback
) -> UnsafeMutableRawPointer {
    let session = FileSession(
        locale: Locale(identifier: String(cString: locale)), context: context, callback: callback)
    session.begin()
    return Unmanaged.passRetained(session).toOpaque()
}

/// Returns false if the recognizer still has enough to do; try again later.
@_cdecl("file_speech_push")
public func fileSpeechPush(_ handle: UnsafeMutableRawPointer, _ samples: UnsafePointer<Int16>, _ count: Int) -> Bool {
    Unmanaged<FileSession>.fromOpaque(handle).takeUnretainedValue().push(samples, count: count)
}

/// The rest of the words still arrive before `closed`.
@_cdecl("file_speech_finish")
public func fileSpeechFinish(_ handle: UnsafeMutableRawPointer) {
    Unmanaged<FileSession>.fromOpaque(handle).takeUnretainedValue().finish()
}

/// Consumes the handle, and stops the recognizer if it is not done.
@_cdecl("file_speech_free")
public func fileSpeechFree(_ handle: UnsafeMutableRawPointer) {
    Unmanaged<FileSession>.fromOpaque(handle).takeRetainedValue().cancel()
}

private let separator = "\u{1f}"

private func separated(_ text: String) -> String {
    let tokenizer = NLTokenizer(unit: .word)
    tokenizer.string = text
    var parts = ""
    var end = text.startIndex
    func add(upTo start: String.Index) {
        let skipped = String(text[end..<start])
        // Where languages mix, the tokenizer passes over some words.
        if skipped.contains(where: \.isLetter), skipped != text {
            parts += (parts.isEmpty ? "" : separator) + separated(skipped)
        } else {
            // Spaces and punctuation stay with the word before them.
            parts += skipped
        }
    }
    for range in tokenizer.tokens(for: text.startIndex..<text.endIndex) {
        add(upTo: range.lowerBound)
        parts += (parts.isEmpty ? "" : separator) + text[range]
        end = range.upperBound
    }
    add(upTo: text.endIndex)
    return parts
}

/// Returns the text with a unit separator between its words, for the caller to free. Chinese has no spaces to
/// go by.
@_cdecl("separate_words")
public func separateWords(_ text: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
    strdup(separated(String(cString: text)))
}
