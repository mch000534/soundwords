import Foundation

/// Turns tokens into text, and holds the fixed tokens of the prompt.
struct Vocabulary {
    private struct Added: Decodable {
        struct Token: Decodable {
            let content: String
        }
        let added_tokens_decoder: [String: Token]
    }

    let start, end, system, user, assistant: [Int32]
    let audioStart, audioEnd: Int32
    /// Between the language and the words.
    private let separator: Int32
    let stops: Set<Int32>
    private let words: [Int32: String]
    private let bytes: [Unicode.Scalar: UInt8]

    init(folder: URL) throws {
        let vocabulary = try JSONDecoder().decode(
            [String: Int32].self, from: Data(contentsOf: folder.appending(path: "vocab.json")))
        let added = try JSONDecoder().decode(
            Added.self, from: Data(contentsOf: folder.appending(path: "tokenizer_config.json")))
        var special: [String: Int32] = [:]
        for (id, token) in added.added_tokens_decoder { special[token.content] = Int32(id) }

        func ids(_ pieces: String...) throws -> [Int32] {
            try pieces.map { piece in
                guard let id = special[piece] ?? vocabulary[piece] else { throw Unsupported("missing token \(piece)") }
                return id
            }
        }
        // `Ċ` is a line break and `Ġ` a space, as in `text`.
        start = try ids("<|im_start|>")
        end = try ids("<|im_end|>", "Ċ")
        system = try ids("system", "Ċ")
        user = try ids("user", "Ċ")
        assistant = try ids("assistant", "Ċ")
        audioStart = try ids("<|audio_start|>")[0]
        audioEnd = try ids("<|audio_end|>")[0]
        separator = try ids("<asr_text>")[0]
        stops = Set(try ids("<|im_end|>", "<|endoftext|>"))
        words = Dictionary(vocabulary.map { ($0.value, $0.key) }, uniquingKeysWith: { first, _ in first })

        // Words are stored with every byte as a printable character; the others start at U+0100.
        var bytes: [Unicode.Scalar: UInt8] = [:]
        var next: UInt32 = 0x100
        for byte in UInt8.min ... UInt8.max {
            switch byte {
            case 0x21 ... 0x7E, 0xA1 ... 0xAC, 0xAE ... 0xFF: bytes[Unicode.Scalar(byte)] = byte
            default:
                bytes[Unicode.Scalar(next)!] = byte
                next += 1
            }
        }
        self.bytes = bytes
    }

    /// The words of a reply, without the language in front of them.
    func transcript(_ tokens: [Int32]) -> String {
        guard let at = tokens.firstIndex(of: separator) else { return text(tokens) }
        return text(Array(tokens[(at + 1)...]))
    }

    /// Special tokens are not words, so they are left out.
    private func text(_ tokens: [Int32]) -> String {
        let bytes = tokens.flatMap { words[$0, default: ""].unicodeScalars.compactMap { self.bytes[$0] } }
        return String(decoding: bytes, as: UTF8.self)
    }
}
