import Foundation
import MLX

struct Unsupported: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

/// The parts of a Qwen3-ASR `config.json` that differ between models.
struct Config: Decodable {
    struct Audio: Decodable {
        let encoder_layers: Int
        let encoder_attention_heads: Int
        let n_window: Int
        let n_window_infer: Int
    }
    struct Text: Decodable {
        let num_hidden_layers: Int
        let num_attention_heads: Int
        let num_key_value_heads: Int
        let head_dim: Int
        let rms_norm_eps: Float
        let rope_theta: Float
    }
    struct Thinker: Decodable {
        let audio_config: Audio
        let text_config: Text
    }
    struct Quantization: Decodable {
        let group_size: Int
    }
    let thinker_config: Thinker
    let quantization: Quantization?
}

/// The model's tensors by name, applied as layers.
private struct Weights {
    let tensors: [String: MLXArray]
    let groupSize: Int

    func callAsFunction(_ name: String) throws -> MLXArray {
        guard let tensor = tensors[name] else { throw Unsupported("missing \(name)") }
        return tensor
    }

    /// Bits per weight, which may differ between layers.
    private func bits(_ weight: MLXArray, _ scales: MLXArray) -> Int {
        weight.dim(-1) * 32 / (scales.dim(-1) * groupSize)
    }

    func linear(_ name: String, _ x: MLXArray) throws -> MLXArray {
        let weight = try self("\(name).weight")
        var y: MLXArray
        if let scales = tensors["\(name).scales"] {
            y = quantizedMM(
                x, weight, scales: scales, biases: tensors["\(name).biases"], transpose: true,
                groupSize: groupSize, bits: bits(weight, scales))
        } else {
            y = matmul(x, weight.T)
        }
        if let bias = tensors["\(name).bias"] { y = y + bias }
        return y
    }

    func embedding(_ name: String, _ ids: MLXArray) throws -> MLXArray {
        let weight = try self("\(name).weight")
        guard let scales = tensors["\(name).scales"] else { return weight[ids] }
        return dequantized(
            weight[ids], scales: scales[ids], biases: tensors["\(name).biases"]?[ids],
            groupSize: groupSize, bits: bits(weight, scales))
    }

    func layerNorm(_ name: String, _ x: MLXArray) throws -> MLXArray {
        MLXFast.layerNorm(x, weight: try self("\(name).weight"), bias: try self("\(name).bias"), eps: 1e-5)
    }

    func convolution(_ name: String, _ x: MLXArray) throws -> MLXArray {
        conv2d(x, try self("\(name).weight"), stride: 2, padding: 1) + (try self("\(name).bias"))
    }
}

private func gelu(_ x: MLXArray) -> MLXArray {
    x * 0.5 * (1 + erf(x * Float(0.5).squareRoot()))
}

/// Splits the last axis into attention heads: `[1, time, heads * size]` to `[1, heads, time, size]`.
private func heads(_ x: MLXArray, _ count: Int) -> MLXArray {
    x.reshaped(1, x.dim(1), count, -1).transposed(0, 2, 1, 3)
}

private func joined(_ x: MLXArray) -> MLXArray {
    x.transposed(0, 2, 1, 3).reshaped(1, x.dim(2), -1)
}

/// Qwen3-ASR of any size and quantization, for one caption at a time.
final class Model {
    private typealias Cache = [(keys: MLXArray, values: MLXArray)]

    private let audio: Config.Audio
    private let text: Config.Text
    private let weights: Weights
    private let vocabulary: Vocabulary
    private let spectrogram = Spectrogram()

    init(folder: URL) throws {
        let config = try JSONDecoder().decode(
            Config.self, from: Data(contentsOf: folder.appending(path: "config.json")))
        audio = config.thinker_config.audio_config
        text = config.thinker_config.text_config
        vocabulary = try Vocabulary(folder: folder)

        var tensors: [String: MLXArray] = [:]
        let files = try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        for file in files where file.pathExtension == "safetensors" {
            for (name, tensor) in try loadArrays(url: file) {
                // Models that were not converted for MLX prefix their names and order the
                // dimensions of convolutions differently.
                let name = name.hasPrefix("thinker.") ? String(name.dropFirst(8)) : name
                let foreign = tensor.ndim == 4 && tensor.dim(2) == 3 && tensor.dim(3) == 3
                tensors[name] = foreign ? tensor.transposed(0, 2, 3, 1) : tensor
            }
        }
        weights = Weights(tensors: tensors, groupSize: config.quantization?.group_size ?? 64)
        // Fails now rather than at the first caption if the model is not what it claims to be.
        eval(Array(tensors.values))
        _ = try transcribe([Float](repeating: 0, count: 16_000))
    }

    /// The model first names the language it hears, which is left to it, and then writes down what was said.
    func transcribe(_ samples: [Float]) throws -> String {
        let sound = try encode(spectrogram(samples))
        let v = vocabulary
        let before = v.start + v.system + v.end + v.start + v.user + [v.audioStart]
        let after = [v.audioEnd] + v.end + v.start + v.assistant
        let prompt = concatenated(
            [try embed(before), sound.expandedDimensions(axis: 0), try embed(after)], axis: 1)

        var cache: Cache = []
        var token = argMax(try decode(prompt, &cache), axis: -1)
        var tokens: [Int32] = []
        // Fast speech needs far less; this stops a model that has started to repeat itself.
        let limit = 32 + samples.count / 16_000 * 20
        while tokens.count < limit {
            // The GPU works on the next token while this one is being read.
            let next = argMax(try decode(weights.embedding("model.embed_tokens", token), &cache), axis: -1)
            asyncEval(next)
            let id = token.item(Int32.self)
            if v.stops.contains(id) { break }
            tokens.append(id)
            token = next
        }
        return v.transcript(tokens)
    }

    private func embed(_ ids: [Int32]) throws -> MLXArray {
        try weights.embedding("model.embed_tokens", MLXArray(ids).expandedDimensions(axis: 0))
    }

    /// Turns a spectrogram, `[frames, bands]`, into embeddings for the decoder.
    private func encode(_ frames: MLXArray) throws -> MLXArray {
        let chunk = audio.n_window * 2
        let count = frames.dim(0)
        let lengths = stride(from: 0, to: count, by: chunk).map { min(chunk, count - $0) }
        let longest = lengths[0]
        let missing = lengths.count * longest - count
        let filled = padded(frames, widths: [[0, missing], [0, 0]])

        // [chunks, bands, frames, 1]
        var x = filled.reshaped(lengths.count, longest, -1).transposed(0, 2, 1).expandedDimensions(axis: -1)
        for name in ["conv2d1", "conv2d2", "conv2d3"] {
            x = gelu(try weights.convolution("audio_tower.\(name)", x))
        }
        x = x.transposed(0, 2, 3, 1).reshaped(lengths.count, x.dim(2), -1)
        x = try weights.linear("audio_tower.conv_out", x)
        x = x + positions(x.dim(1), x.dim(2)).asType(x.dtype)

        // Each convolution halves the length, rounding up.
        let shrunk = lengths.map { (($0 + 1) / 2 + 1) / 2 }.map { ($0 + 1) / 2 }
        x = concatenated(shrunk.enumerated().map { x[$0.offset, 0 ..< $0.element] }, axis: 0)

        // Sound only attends to sound in the same window of a few seconds.
        let window = shrunk[0] * (audio.n_window_infer / chunk)
        var mask: MLXArray?
        if x.dim(0) > window {
            let windows = MLXArray((0 ..< x.dim(0)).map { Int32($0 / window) })
            mask = windows.expandedDimensions(axis: 1) .== windows.expandedDimensions(axis: 0)
        }
        x = x.expandedDimensions(axis: 0)
        for layer in 0 ..< audio.encoder_layers {
            let name = "audio_tower.layers.\(layer)"
            let y = try weights.layerNorm("\(name).self_attn_layer_norm", x)
            let query = heads(try weights.linear("\(name).self_attn.q_proj", y), audio.encoder_attention_heads)
            let attended = MLXFast.scaledDotProductAttention(
                queries: query,
                keys: heads(try weights.linear("\(name).self_attn.k_proj", y), audio.encoder_attention_heads),
                values: heads(try weights.linear("\(name).self_attn.v_proj", y), audio.encoder_attention_heads),
                scale: 1 / Float(query.dim(-1)).squareRoot(), mask: mask)
            x = x + (try weights.linear("\(name).self_attn.out_proj", joined(attended)))
            let z = try weights.layerNorm("\(name).final_layer_norm", x)
            x = x + (try weights.linear("\(name).fc2", gelu(try weights.linear("\(name).fc1", z))))
        }
        x = try weights.layerNorm("audio_tower.ln_post", x[0])
        return try weights.linear("audio_tower.proj2", gelu(try weights.linear("audio_tower.proj1", x)))
    }

    /// Sine and cosine position embeddings.
    private func positions(_ length: Int, _ size: Int) -> MLXArray {
        let half = size / 2
        let step = log(Float(10_000)) / Float(half - 1)
        let rates = exp(MLXArray((0 ..< half).map { -step * Float($0) }))
        let angles = MLXArray((0 ..< length).map(Float.init)).expandedDimensions(axis: 1) * rates
        return concatenated([sin(angles), cos(angles)], axis: 1)
    }

    /// Runs the decoder on `x`, adds to `cache` and returns the scores of the next token.
    private func decode(_ input: MLXArray, _ cache: inout Cache) throws -> MLXArray {
        var x = input
        let start = cache.first?.keys.dim(2) ?? 0
        let first = cache.isEmpty
        for layer in 0 ..< text.num_hidden_layers {
            let name = "model.layers.\(layer)"
            let y = try norm("\(name).input_layernorm", x)
            func rotated(_ x: MLXArray) -> MLXArray {
                MLXFast.RoPE(
                    x, dimensions: text.head_dim, traditional: false, base: text.rope_theta, scale: 1,
                    offset: start)
            }
            let queries = rotated(
                try norm(
                    "\(name).self_attn.q_norm",
                    heads(try weights.linear("\(name).self_attn.q_proj", y), text.num_attention_heads)))
            var keys = rotated(
                try norm(
                    "\(name).self_attn.k_norm",
                    heads(try weights.linear("\(name).self_attn.k_proj", y), text.num_key_value_heads)))
            var values = heads(try weights.linear("\(name).self_attn.v_proj", y), text.num_key_value_heads)
            if first {
                cache.append((keys, values))
            } else {
                keys = concatenated([cache[layer].keys, keys], axis: 2)
                values = concatenated([cache[layer].values, values], axis: 2)
                cache[layer] = (keys, values)
            }
            let attended = MLXFast.scaledDotProductAttention(
                queries: queries, keys: keys, values: values,
                scale: 1 / Float(text.head_dim).squareRoot(), mask: first ? .causal : .none)
            x = x + (try weights.linear("\(name).self_attn.o_proj", joined(attended)))
            let z = try norm("\(name).post_attention_layernorm", x)
            let gate = try weights.linear("\(name).mlp.gate_proj", z)
            x = x + (try weights.linear(
                "\(name).mlp.down_proj",
                gate * sigmoid(gate) * (try weights.linear("\(name).mlp.up_proj", z))))
        }
        x = try norm("model.norm", x[0..., (x.dim(1) - 1)..., 0...])
        // Most models reuse the embeddings to score tokens.
        let scorer = weights.tensors["lm_head.weight"] == nil ? "model.embed_tokens" : "lm_head"
        return try weights.linear(scorer, x)
    }

    private func norm(_ name: String, _ x: MLXArray) throws -> MLXArray {
        MLXFast.rmsNorm(x, weight: try weights("\(name).weight"), eps: text.rms_norm_eps)
    }
}
