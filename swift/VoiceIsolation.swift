import AudioToolbox

private struct Failure: Error {
    let status: OSStatus
}

private func check(_ status: OSStatus) throws {
    if status != noErr { throw Failure(status: status) }
}

/// macOS's own voice isolation, which takes noise and reverberation out of a recording.
private final class VoiceIsolation {
    private static let most = 4096

    private var unit: AudioUnit?
    private var time = AudioTimeStamp()
    private var next: UnsafePointer<Float>?

    func open(rate: Double) throws {
        time.mFlags = .sampleTimeValid
        var kind = AudioComponentDescription(
            componentType: kAudioUnitType_Effect, componentSubType: kAudioUnitSubType_AUSoundIsolation,
            componentManufacturer: kAudioUnitManufacturer_Apple, componentFlags: 0, componentFlagsMask: 0)
        guard let component = AudioComponentFindNext(nil, &kind) else {
            throw Failure(status: kAudioUnitErr_InvalidElement)
        }
        try check(AudioComponentInstanceNew(component, &unit))
        guard let unit else { throw Failure(status: kAudioUnitErr_Uninitialized) }

        let sample = UInt32(MemoryLayout<Float>.size)
        var format = AudioStreamBasicDescription(
            mSampleRate: rate, mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagsNativeFloatPacked | kAudioFormatFlagIsNonInterleaved,
            mBytesPerPacket: sample, mFramesPerPacket: 1, mBytesPerFrame: sample, mChannelsPerFrame: 1,
            mBitsPerChannel: sample * 8, mReserved: 0)
        for scope in [kAudioUnitScope_Input, kAudioUnitScope_Output] {
            try check(
                AudioUnitSetProperty(
                    unit, kAudioUnitProperty_StreamFormat, scope, 0, &format,
                    UInt32(MemoryLayout<AudioStreamBasicDescription>.size)))
        }
        var most = UInt32(Self.most)
        try check(
            AudioUnitSetProperty(
                unit, kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, 0, &most,
                UInt32(MemoryLayout<UInt32>.size)))
        var source = AURenderCallbackStruct(
            inputProc: { context, _, _, _, frames, buffers in
                let isolation = Unmanaged<VoiceIsolation>.fromOpaque(context).takeUnretainedValue()
                guard let next = isolation.next, let buffers else { return kAudioUnitErr_NoConnection }
                UnsafeMutableAudioBufferListPointer(buffers)[0].mData?.copyMemory(
                    from: next, byteCount: Int(frames) * MemoryLayout<Float>.size)
                return noErr
            }, inputProcRefCon: Unmanaged.passUnretained(self).toOpaque())
        try check(
            AudioUnitSetProperty(
                unit, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &source,
                UInt32(MemoryLayout<AURenderCallbackStruct>.size)))
        try check(AudioUnitInitialize(unit))
        // The high quality model sounds better, but speech recognition makes more mistakes with it.
        try check(
            AudioUnitSetParameter(
                unit, AudioUnitParameterID(kAUSoundIsolationParam_SoundToIsolate), kAudioUnitScope_Global, 0,
                Float(kAUSoundIsolationSoundType_Voice), 0))
    }

    /// Gives back as many samples as it takes, but late by about 60 ms.
    func process(_ samples: UnsafePointer<Float>, _ result: UnsafeMutablePointer<Float>, _ count: Int) throws {
        guard let unit else { throw Failure(status: kAudioUnitErr_Uninitialized) }
        var done = 0
        while done < count {
            let frames = min(count - done, Self.most)
            let bytes = frames * MemoryLayout<Float>.size
            next = samples + done
            defer { next = nil }
            var buffers = AudioBufferList(
                mNumberBuffers: 1,
                mBuffers: AudioBuffer(mNumberChannels: 1, mDataByteSize: UInt32(bytes), mData: result + done))
            var flags = AudioUnitRenderActionFlags()
            try check(AudioUnitRender(unit, &flags, &time, 0, UInt32(frames), &buffers))
            // It may answer with a buffer of its own.
            if let data = buffers.mBuffers.mData, data != UnsafeMutableRawPointer(result + done) {
                UnsafeMutableRawPointer(result + done).copyMemory(from: data, byteCount: bytes)
            }
            time.mSampleTime += Double(frames)
            done += frames
        }
    }

    deinit {
        guard let unit else { return }
        AudioUnitUninitialize(unit)
        AudioComponentInstanceDispose(unit)
    }
}

/// Returns nothing if it fails, and says why in `status`.
@_cdecl("voice_isolation_open")
public func voiceIsolationOpen(_ rate: Double, _ status: UnsafeMutablePointer<Int32>) -> UnsafeMutableRawPointer? {
    let isolation = VoiceIsolation()
    do {
        try isolation.open(rate: rate)
    } catch {
        status.pointee = (error as? Failure)?.status ?? -1
        return nil
    }
    return Unmanaged.passRetained(isolation).toOpaque()
}

@_cdecl("voice_isolation_process")
public func voiceIsolationProcess(
    _ handle: UnsafeMutableRawPointer, _ samples: UnsafePointer<Float>, _ result: UnsafeMutablePointer<Float>,
    _ count: Int
) -> Int32 {
    do {
        try Unmanaged<VoiceIsolation>.fromOpaque(handle).takeUnretainedValue().process(samples, result, count)
        return noErr
    } catch {
        return (error as? Failure)?.status ?? -1
    }
}

@_cdecl("voice_isolation_close")
public func voiceIsolationClose(_ handle: UnsafeMutableRawPointer) {
    Unmanaged<VoiceIsolation>.fromOpaque(handle).release()
}
