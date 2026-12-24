import CoreAudio
import Foundation

/// Mono samples, or a negative count when recording has to start again.
public typealias SamplesCallback = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<Float>?, Int) -> Void

private struct Failure: Error {
    let status: OSStatus
}

private func check(_ status: OSStatus) throws {
    if status != noErr { throw Failure(status: status) }
}

/// Records what every app on this Mac plays, whichever output it goes to.
private final class SystemAudio {
    private let queue = DispatchQueue(label: "local.st.captions.system-audio")
    private var tap = AudioObjectID(kAudioObjectUnknown)
    private var device = AudioObjectID(kAudioObjectUnknown)
    private var procedure: AudioDeviceIOProcID?
    private var outputChanged: AudioObjectPropertyListenerBlock?
    private var defaultOutput = AudioObjectPropertyAddress(
        mSelector: kAudioHardwarePropertyDefaultOutputDevice, mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain)
    private(set) var rate = 0.0

    func start(_ context: UnsafeMutableRawPointer?, _ callback: @escaping SamplesCallback) throws {
        let description = CATapDescription(monoGlobalTapButExcludeProcesses: [])
        description.isPrivate = true
        try check(AudioHardwareCreateProcessTap(description, &tap))

        var address = AudioObjectPropertyAddress(
            mSelector: kAudioTapPropertyFormat, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var format = AudioStreamBasicDescription()
        var size = UInt32(MemoryLayout<AudioStreamBasicDescription>.size)
        try check(AudioObjectGetPropertyData(tap, &address, 0, nil, &size, &format))
        rate = format.mSampleRate

        // A tap can only be read through a device that contains it.
        let settings: [String: Any] = [
            kAudioAggregateDeviceNameKey: "Captions",
            kAudioAggregateDeviceUIDKey: UUID().uuidString,
            kAudioAggregateDeviceIsPrivateKey: true,
            kAudioAggregateDeviceTapAutoStartKey: true,
            kAudioAggregateDeviceTapListKey: [
                [
                    kAudioSubTapUIDKey: description.uuid.uuidString,
                    kAudioSubTapDriftCompensationKey: true,
                ]
            ],
        ]
        try check(AudioHardwareCreateAggregateDevice(settings as CFDictionary, &device))
        try check(
            AudioDeviceCreateIOProcIDWithBlock(&procedure, device, queue) { _, input, _, _, _ in
                let buffer = input.pointee.mBuffers
                guard let data = buffer.mData else { return }
                callback(
                    context, data.assumingMemoryBound(to: Float.self),
                    Int(buffer.mDataByteSize) / MemoryLayout<Float>.size)
            })
        try check(AudioDeviceStart(device, procedure))

        // Another output can have another sample rate.
        let changed: AudioObjectPropertyListenerBlock = { _, _ in callback(context, nil, -1) }
        try check(
            AudioObjectAddPropertyListenerBlock(
                AudioObjectID(kAudioObjectSystemObject), &defaultOutput, queue, changed))
        outputChanged = changed
    }

    /// No callback arrives after this returns.
    func stop() {
        if let outputChanged {
            AudioObjectRemovePropertyListenerBlock(
                AudioObjectID(kAudioObjectSystemObject), &defaultOutput, queue, outputChanged)
        }
        if let procedure {
            AudioDeviceStop(device, procedure)
            AudioDeviceDestroyIOProcID(device, procedure)
        }
        if device != kAudioObjectUnknown { AudioHardwareDestroyAggregateDevice(device) }
        if tap != kAudioObjectUnknown { AudioHardwareDestroyProcessTap(tap) }
        queue.sync {}
    }
}

/// Returns nil and an error code if macOS refuses. Without the user's permission it does not, but
/// every sample is zero.
@_cdecl("system_audio_start")
public func systemAudioStart(
    _ context: UnsafeMutableRawPointer?, _ callback: @escaping SamplesCallback,
    _ rate: UnsafeMutablePointer<Double>, _ status: UnsafeMutablePointer<Int32>
) -> UnsafeMutableRawPointer? {
    let audio = SystemAudio()
    do {
        try audio.start(context, callback)
    } catch {
        audio.stop()
        status.pointee = (error as? Failure)?.status ?? -1
        return nil
    }
    rate.pointee = audio.rate
    return Unmanaged.passRetained(audio).toOpaque()
}

@_cdecl("system_audio_stop")
public func systemAudioStop(_ handle: UnsafeMutableRawPointer) {
    Unmanaged<SystemAudio>.fromOpaque(handle).takeRetainedValue().stop()
}
