import Foundation
import MLX
import MLXFFT

/// Whisper's log-mel spectrogram, which Qwen3-ASR was trained on.
struct Spectrogram {
    private static let size = 400
    private static let hop = 160
    private static let bands = 128
    /// The model does not expect anything shorter than half a second.
    private static let shortest = 8_000

    private let window: MLXArray
    /// `[frequencies, bands]`
    private let filters: MLXArray

    init() {
        window = MLXArray((0 ..< Self.size).map { 0.5 - 0.5 * cos(2 * Float.pi * Float($0) / Float(Self.size)) })

        // Slaney's scale: linear up to 1 kHz, then logarithmic.
        let step = log(6.4) / 27
        let top = 15 + log(8_000 / 1_000.0) / step
        let edges = (0 ..< Self.bands + 2).map { index -> Double in
            let mel = top * Double(index) / Double(Self.bands + 1)
            return mel < 15 ? mel * 200 / 3 : 1_000 * exp((mel - 15) * step)
        }
        let frequencies = Self.size / 2 + 1
        var values = [Float](repeating: 0, count: frequencies * Self.bands)
        for frequency in 0 ..< frequencies {
            let hertz = Double(frequency) * 16_000 / Double(Self.size)
            for band in 0 ..< Self.bands {
                let (low, middle, high) = (edges[band], edges[band + 1], edges[band + 2])
                let height = min((hertz - low) / (middle - low), (high - hertz) / (high - middle))
                values[frequency * Self.bands + band] = Float(max(0, height) * 2 / (high - low))
            }
        }
        filters = MLXArray(values, [frequencies, Self.bands])
    }

    /// Returns `[frames, bands]`, a hundred frames per second.
    func callAsFunction(_ audio: [Float]) -> MLXArray {
        let audio = audio + [Float](repeating: 0, count: max(0, Self.shortest - audio.count))
        let half = Self.size / 2
        let mirrored = audio[1 ... half].reversed() + audio + audio[(audio.count - half - 1) ..< audio.count - 1].reversed()
        let count = audio.count / Self.hop
        let frames = asStrided(MLXArray(Array(mirrored)), [count, Self.size], strides: [Self.hop, 1])
        let power = MLXFFT.rfft(frames * window).abs().square()
        let mel = log10(maximum(matmul(power, filters), 1e-10))
        return (maximum(mel, mel.max() - 8) + 4) / 4
    }
}
