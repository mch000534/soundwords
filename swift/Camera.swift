import AVFoundation
import AppKit

/// Writes what a camera and a microphone deliver to an MP4, without the pauses.
final class Film {
    private let writer: AVAssetWriter
    private let video: AVAssetWriterInput
    private let audio: AVAssetWriterInput
    /// When it was rolling, by the clock of the samples. The last part has no end while it is.
    private var parts: [(start: CMTime, end: CMTime?)] = []
    private var lastFrame: CMTime?
    /// How much sound there is. It is kept without gaps, as the encoder leaves those out, which would put
    /// the sound further ahead of the picture with every pause.
    private var soundEnd = CMTime.zero
    private static let tolerance = CMTime(value: 10, timescale: 1000)

    /// What the microphone has to deliver.
    static let sound: [String: Any] = [
        AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 48000, AVNumberOfChannelsKey: 1,
        AVLinearPCMBitDepthKey: 32, AVLinearPCMIsFloatKey: true, AVLinearPCMIsNonInterleaved: false,
        AVLinearPCMIsBigEndianKey: false,
    ]

    /// `size` is that of the pictures. What macOS recommends for a camera can lack it, without which the
    /// writer ends the app.
    init(_ url: URL, size: CMVideoDimensions) throws {
        writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        // Leaves a file that can be played if the app does not get to finish it.
        writer.movieFragmentInterval = CMTime(seconds: 5, preferredTimescale: 600)
        let pictures: [String: Any] = [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: Int(size.width),
            AVVideoHeightKey: Int(size.height),
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: Int(size.width) * Int(size.height) * 4,
                // Frames out of order and a film in fragments fail together now and then (error -16341).
                AVVideoAllowFrameReorderingKey: false,
            ],
        ]
        let sound: [String: Any] = [
            AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 48000, AVNumberOfChannelsKey: 1,
            AVEncoderBitRateKey: 128_000,
        ]
        guard size.width > 0, size.height > 0, writer.canApply(outputSettings: pictures, forMediaType: .video),
            writer.canApply(outputSettings: sound, forMediaType: .audio)
        else { throw CocoaError(.featureUnsupported) }
        video = AVAssetWriterInput(mediaType: .video, outputSettings: pictures)
        audio = AVAssetWriterInput(mediaType: .audio, outputSettings: sound)
        for input in [video, audio] {
            input.expectsMediaDataInRealTime = true
            writer.add(input)
        }
        guard writer.startWriting() else { throw writer.error ?? CocoaError(.fileWriteUnknown) }
        writer.startSession(atSourceTime: .zero)
    }

    func roll(_ on: Bool, at time: CMTime) {
        let rolling = parts.last.map { $0.end == nil } ?? false
        if on, !rolling { parts.append((time, nil)) }
        if !on, rolling { parts[parts.count - 1].end = time }
    }

    /// Where something belongs in the film. It can arrive after the pause that followed it has begun.
    private func place(_ time: CMTime) -> CMTime? {
        var before = CMTime.zero
        for (start, end) in parts {
            if time >= start, end.map({ time < $0 }) ?? true { return before + (time - start) }
            if let end { before = before + (end - start) }
        }
        return nil
    }

    /// Returns why nothing more can be written, if so.
    func add(_ sample: CMSampleBuffer, isVideo: Bool) -> String? {
        guard writer.status == .writing else { return writer.error?.localizedDescription ?? "" }
        let input = isVideo ? video : audio
        let time = sample.presentationTimeStamp
        guard let place = place(time), input.isReadyForMoreMediaData else { return nil }
        if isVideo {
            if let lastFrame, place <= lastFrame { return nil }
            lastFrame = place
            return append(sample, to: video, at: place)
        }
        if place < soundEnd - Self.tolerance { return nil }
        if place > soundEnd + Self.tolerance, let silence = silence(place - soundEnd, like: sample) {
            if let reason = append(silence, to: audio, at: soundEnd) { return reason }
            soundEnd = soundEnd + silence.duration
            guard audio.isReadyForMoreMediaData else { return nil }
        }
        defer { soundEnd = soundEnd + sample.duration }
        return append(sample, to: audio, at: soundEnd)
    }

    private func append(_ sample: CMSampleBuffer, to input: AVAssetWriterInput, at place: CMTime) -> String? {
        let shift = place - sample.presentationTimeStamp
        guard
            let timing = try? sample.sampleTimingInfos().map({
                CMSampleTimingInfo(
                    duration: $0.duration, presentationTimeStamp: $0.presentationTimeStamp + shift,
                    decodeTimeStamp: .invalid)
            }),
            let copy = try? CMSampleBuffer(copying: sample, withNewTiming: timing)
        else { return nil }
        return input.append(copy) ? nil : writer.error?.localizedDescription ?? ""
    }

    private func silence(_ length: CMTime, like sample: CMSampleBuffer) -> CMSampleBuffer? {
        guard let format = sample.formatDescription, let layout = format.audioStreamBasicDescription,
            layout.mFormatID == kAudioFormatLinearPCM, layout.mSampleRate > 0
        else { return nil }
        let frames = Int((length.seconds * layout.mSampleRate).rounded())
        let separate = layout.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0
        let bytes = frames * Int(layout.mBytesPerFrame) * (separate ? Int(layout.mChannelsPerFrame) : 1)
        var data: CMBlockBuffer?
        guard frames > 0,
            CMBlockBufferCreateWithMemoryBlock(
                allocator: nil, memoryBlock: nil, blockLength: bytes, blockAllocator: nil, customBlockSource: nil,
                offsetToData: 0, dataLength: bytes, flags: kCMBlockBufferAssureMemoryNowFlag,
                blockBufferOut: &data) == noErr, let data,
            CMBlockBufferFillDataBytes(with: 0, blockBuffer: data, offsetIntoDestination: 0, dataLength: bytes)
                == noErr
        else { return nil }
        var silence: CMSampleBuffer?
        CMAudioSampleBufferCreateReadyWithPacketDescriptions(
            allocator: nil, dataBuffer: data, formatDescription: format, sampleCount: frames,
            presentationTimeStamp: .zero, packetDescriptions: nil, sampleBufferOut: &silence)
        return silence
    }

    /// Returns whether there is a film. Blocks until it has been written.
    func finish() -> Bool {
        guard lastFrame != nil, writer.status == .writing else {
            let empty = lastFrame == nil
            if writer.status == .writing { writer.cancelWriting() }
            if empty { try? FileManager.default.removeItem(at: writer.outputURL) }
            return false
        }
        let length = parts.reduce(CMTime.zero) { $0 + (($1.end ?? $1.start) - $1.start) }
        writer.endSession(atSourceTime: length)
        video.markAsFinished()
        audio.markAsFinished()
        let written = DispatchSemaphore(value: 0)
        writer.finishWriting { written.signal() }
        written.wait()
        return writer.status == .completed
    }
}

/// What the camera sees, in a corner of the window. It can be dragged elsewhere.
private final class Preview: NSView {
    private static let size = NSSize(width: 224, height: 126)
    private var grip = NSPoint.zero

    init(_ session: AVCaptureSession, in parent: NSView) {
        // Above the controls, and opposite the options.
        let bottom: CGFloat = 104
        let y = parent.isFlipped ? parent.bounds.height - bottom - Self.size.height : bottom
        super.init(frame: NSRect(origin: NSPoint(x: 12, y: y), size: Self.size))
        autoresizingMask = [.maxXMargin, parent.isFlipped ? .minYMargin : .maxYMargin]
        let picture = AVCaptureVideoPreviewLayer(session: session)
        picture.videoGravity = .resizeAspect
        picture.backgroundColor = NSColor.black.cgColor
        picture.cornerRadius = 10
        picture.masksToBounds = true
        picture.borderWidth = 1
        picture.borderColor = NSColor.white.withAlphaComponent(0.3).cgColor
        // As in a mirror, which people are used to. The film is not.
        if let connection = picture.connection, connection.isVideoMirroringSupported {
            connection.automaticallyAdjustsVideoMirroring = false
            connection.isVideoMirrored = true
        }
        layer = picture
        wantsLayer = true
    }

    required init?(coder: NSCoder) { nil }

    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        grip = convert(event.locationInWindow, from: nil)
    }

    override func mouseDragged(with event: NSEvent) {
        guard let superview else { return }
        let mouse = superview.convert(event.locationInWindow, from: nil)
        // Its own coordinates go up, whichever way those of the window go.
        let below = superview.isFlipped ? bounds.height - grip.y : grip.y
        move(to: NSPoint(x: mouse.x - grip.x, y: mouse.y - below))
    }

    override func resize(withOldSuperviewSize oldSize: NSSize) {
        super.resize(withOldSuperviewSize: oldSize)
        move(to: frame.origin)
    }

    private func move(to origin: NSPoint) {
        guard let room = superview?.bounds.size else { return }
        setFrameOrigin(
            NSPoint(
                x: min(max(origin.x, 0), max(0, room.width - frame.width)),
                y: min(max(origin.y, 0), max(0, room.height - frame.height))))
    }
}

/// The teleprompter's window, for the preview.
private nonisolated(unsafe) weak var stage: NSWindow?

@_cdecl("camera_window")
public func cameraWindow(_ window: UnsafeMutableRawPointer) {
    stage = Unmanaged<NSWindow>.fromOpaque(window).takeUnretainedValue()
}

/// Why the camera cannot be used any more.
public typealias CameraFailure = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>) -> Void

private enum Refusal: Int32, Error {
    case noCamera = 1
    case unusable, noMicrophone, noPicture
}

private final class Camera: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate,
    AVCaptureAudioDataOutputSampleBufferDelegate, @unchecked Sendable
{
    private let session = AVCaptureSession()
    private let picture = AVCaptureVideoDataOutput()
    private let sound = AVCaptureAudioDataOutput()
    /// Everything below is only used on it.
    private let queue = DispatchQueue(label: "local.st.captions.camera")
    private var film: Film?
    private var fail: ((String) -> Void)?
    private var size: CMVideoDimensions?
    private var firstFrame: DispatchSemaphore? = DispatchSemaphore(value: 0)
    private var observers: [NSObjectProtocol] = []
    /// Only used on the main thread.
    private var preview: Preview?
    private var closed = false

    /// Blocks until there is a picture.
    func open(_ id: String?, microphone: String?, _ fail: @escaping (String) -> Void) throws {
        let camera = id.map { AVCaptureDevice(uniqueID: $0) } ?? AVCaptureDevice.default(for: .video)
        guard let camera else { throw Refusal.noCamera }
        let named = microphone.map { AVCaptureDevice(uniqueID: $0) }
        guard let microphone = named ?? AVCaptureDevice.default(for: .audio) else { throw Refusal.noMicrophone }

        session.beginConfiguration()
        for (device, refusal) in [(camera, Refusal.unusable), (microphone, .noMicrophone)] {
            guard let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input) else {
                session.commitConfiguration()
                throw refusal
            }
            session.addInput(input)
        }
        session.sessionPreset = session.canSetSessionPreset(.hd1920x1080) ? .hd1920x1080 : .high
        picture.setSampleBufferDelegate(self, queue: queue)
        sound.audioSettings = Film.sound
        sound.setSampleBufferDelegate(self, queue: queue)
        for output in [picture, sound] {
            guard session.canAddOutput(output) else {
                session.commitConfiguration()
                throw Refusal.unusable
            }
            session.addOutput(output)
        }
        session.commitConfiguration()

        let waiting = queue.sync { firstFrame }
        session.startRunning()
        guard waiting?.wait(timeout: .now() + 12) == .success else {
            session.stopRunning()
            throw Refusal.noPicture
        }
        queue.sync { self.fail = fail }
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: AVCaptureSession.runtimeErrorNotification, object: session, queue: nil) {
                [weak self] note in
                let error = note.userInfo?[AVCaptureSessionErrorKey] as? Error
                self?.failed(error?.localizedDescription ?? "")
            },
            center.addObserver(forName: AVCaptureDevice.wasDisconnectedNotification, object: nil, queue: nil) {
                [weak self] note in
                guard let lost = note.object as? AVCaptureDevice,
                    [camera.uniqueID, microphone.uniqueID].contains(lost.uniqueID)
                else { return }
                self?.failed(lost.localizedName)
            },
        ]
    }

    private func failed(_ reason: String) {
        queue.async {
            self.fail?(reason)
            self.fail = nil
        }
    }

    private var now: CMTime {
        CMClockGetTime(session.synchronizationClock ?? CMClockGetHostTimeClock())
    }

    func captureOutput(
        _ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection
    ) {
        if output === picture { size = sample.formatDescription?.dimensions }
        if output === picture, let firstFrame {
            firstFrame.signal()
            self.firstFrame = nil
        }
        if let reason = film?.add(sample, isVideo: output === picture) {
            fail?(reason)
            fail = nil
        }
    }

    func start(_ path: String) -> Bool {
        queue.sync {
            film = size.flatMap { try? Film(URL(fileURLWithPath: path), size: $0) }
            return film != nil
        }
    }

    func roll(_ on: Bool) {
        let time = now
        queue.sync { film?.roll(on, at: time) }
    }

    /// Ends the film, and returns whether there is one.
    func finish() -> Bool {
        roll(false)
        // For what was filmed just before, and is still on its way.
        Thread.sleep(forTimeInterval: 0.2)
        let film = queue.sync {
            defer { self.film = nil }
            return self.film
        }
        return film?.finish() ?? false
    }

    func show(_ on: Bool) {
        DispatchQueue.main.async { [self] in
            preview?.removeFromSuperview()
            preview = nil
            guard on, !closed, let parent = stage?.contentView else { return }
            let preview = Preview(session, in: parent)
            parent.addSubview(preview, positioned: .above, relativeTo: nil)
            self.preview = preview
        }
    }

    /// Nothing fails any more after this returns.
    func close() {
        observers.forEach(NotificationCenter.default.removeObserver)
        queue.sync { fail = nil }
        // Not waiting for the main thread, which may be waiting for this.
        DispatchQueue.main.async { [self] in
            closed = true
            preview?.removeFromSuperview()
            preview = nil
        }
        session.stopRunning()
    }
}

private func camera(_ handle: UnsafeMutableRawPointer) -> Camera {
    Unmanaged<Camera>.fromOpaque(handle).takeUnretainedValue()
}

/// Blocks until the user has answered the permission prompt, so never call it on the main thread.
@_cdecl("camera_access")
public func cameraAccess() -> Bool {
    if AVCaptureDevice.authorizationStatus(for: .video) == .authorized { return true }
    let answered = DispatchSemaphore(value: 0)
    nonisolated(unsafe) var granted = false
    AVCaptureDevice.requestAccess(for: .video) {
        granted = $0
        answered.signal()
    }
    answered.wait()
    return granted
}

/// Calls back with the ID and name of each camera.
@_cdecl("camera_list")
public func cameraList(
    _ context: UnsafeMutableRawPointer?,
    _ found: @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>, UnsafePointer<CChar>) -> Void
) {
    let search = AVCaptureDevice.DiscoverySession(
        deviceTypes: [.builtInWideAngleCamera, .continuityCamera, .external], mediaType: .video, position: .unspecified)
    for device in search.devices { found(context, device.uniqueID, device.localizedName) }
}

/// Returns nothing if it fails, with the reason in `refusal`. Blocks until there is a picture.
@_cdecl("camera_open")
public func cameraOpen(
    _ id: UnsafePointer<CChar>?, _ microphone: UnsafePointer<CChar>?, _ context: UnsafeMutableRawPointer?,
    _ failed: @escaping CameraFailure, _ refusal: UnsafeMutablePointer<Int32>
) -> UnsafeMutableRawPointer? {
    let camera = Camera()
    nonisolated(unsafe) let context = context
    do {
        try camera.open(id.map { String(cString: $0) }, microphone: microphone.map { String(cString: $0) }) {
            failed(context, $0)
        }
    } catch {
        refusal.pointee = (error as? Refusal ?? .unusable).rawValue
        return nil
    }
    return Unmanaged.passRetained(camera).toOpaque()
}

@_cdecl("camera_show")
public func cameraShow(_ handle: UnsafeMutableRawPointer, _ on: Bool) {
    camera(handle).show(on)
}

@_cdecl("camera_start")
public func cameraStart(_ handle: UnsafeMutableRawPointer, _ path: UnsafePointer<CChar>) -> Bool {
    camera(handle).start(String(cString: path))
}

@_cdecl("camera_roll")
public func cameraRoll(_ handle: UnsafeMutableRawPointer, _ on: Bool) {
    camera(handle).roll(on)
}

@_cdecl("camera_finish")
public func cameraFinish(_ handle: UnsafeMutableRawPointer) -> Bool {
    camera(handle).finish()
}

@_cdecl("camera_close")
public func cameraClose(_ handle: UnsafeMutableRawPointer) {
    camera(handle).close()
    Unmanaged<Camera>.fromOpaque(handle).release()
}
