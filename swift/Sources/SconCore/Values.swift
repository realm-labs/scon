import Foundation

public enum SconNumber: Equatable {
    case i64(Int64)
    case u64(UInt64)
    case f64(Double)
    static func parse(_ raw: String) throws -> SconNumber {
        if raw.contains(".") || raw.contains("e") || raw.contains("E") {
            guard let value = Double(raw), value.isFinite else { throw SconError(.InvalidNumber, "invalid SCON number \(raw)") }
            return .f64(value)
        }
        if raw == "-0" { throw SconError(.InvalidNumber, "integer negative zero is not canonical") }
        if raw.hasPrefix("-") {
            guard let value = Int64(raw) else { throw SconError(.InvalidNumber, "invalid SCON number \(raw)") }
            return .i64(value)
        }
        guard let value = UInt64(raw) else { throw SconError(.InvalidNumber, "invalid SCON number \(raw)") }
        return .u64(value)
    }
    var text: String {
        switch self {
        case .i64(let value): return String(value)
        case .u64(let value): return String(value)
        case .f64(let value): return canonicalF64Text(value)
        }
    }
    var plain: Any {
        switch self {
        case .i64(let value): return value
        case .u64(let value): return value <= UInt64(Int64.max) ? Int64(value) : value
        case .f64(let value): return value
        }
    }
}

private func canonicalF64Text(_ value: Double) -> String {
    if value == 0 { return value.sign == .minus ? "-0.0" : "0.0" }
    return normalizeShortestDecimal(String(value))
}

private func normalizeShortestDecimal(_ text: String) -> String {
    let negative = text.hasPrefix("-")
    let unsigned = negative ? String(text.dropFirst()) : text
    let characters = Array(unsigned)
    let exponentIndex = characters.firstIndex { $0 == "e" || $0 == "E" }
    let significand = exponentIndex.map { Array(characters[..<$0]) } ?? characters
    let explicitExponent = exponentIndex.map { Int(String(characters[($0 + 1)...]))! } ?? 0
    let pointIndex = significand.firstIndex(of: ".") ?? significand.count
    var digits = significand.filter { $0 != "." }
    let leadingZeroes = digits.prefix { $0 == "0" }.count
    digits.removeFirst(leadingZeroes)
    if digits.isEmpty { return negative ? "-0.0" : "0.0" }

    let decimalPosition = pointIndex + explicitExponent - leadingZeroes
    while digits.count > 1 && digits.last == "0" { digits.removeLast() }
    let scientificExponent = decimalPosition - 1
    let body: String
    if scientificExponent >= -6 && scientificExponent <= 20 {
        if decimalPosition <= 0 {
            body = "0." + String(repeating: "0", count: -decimalPosition) + String(digits)
        } else if decimalPosition >= digits.count {
            body = String(digits) + String(repeating: "0", count: decimalPosition - digits.count) + ".0"
        } else {
            body = String(digits.prefix(decimalPosition)) + "." + String(digits.dropFirst(decimalPosition))
        }
    } else {
        let significandText = digits.count == 1
            ? String(digits)
            : String(digits.prefix(1)) + "." + String(digits.dropFirst())
        body = significandText + "e" + (scientificExponent >= 0 ? "+" : "") + String(scientificExponent)
    }
    return negative ? "-" + body : body
}

public enum SconValue: Equatable {
    case null
    case bool(Bool)
    case number(SconNumber)
    case string(String)
    case array([SconValue])
    case object(SconObject)
}

public struct SconObject: Equatable {
    private var entries: [(String, SconValue)] = []
    private var index: [String: Int] = [:]
    public init() {}
    public var count: Int { entries.count }
    public var pairs: [(String, SconValue)] { entries }
    public subscript(_ key: String) -> SconValue? { get { index[key].map { entries[$0].1 } } set { if let value = newValue { set(key, value) } } }
    public mutating func set(_ key: String, _ value: SconValue) {
        if let i = index[key] { entries[i] = (key, value) } else { index[key] = entries.count; entries.append((key, value)) }
    }
    public static func == (lhs: SconObject, rhs: SconObject) -> Bool {
        lhs.entries.elementsEqual(rhs.entries) { $0.0 == $1.0 && $0.1 == $1.1 }
    }
}

public struct LoadOptions: Sendable {
    public var includeRoot: String?
    public var maxFileSize = 16 * 1024 * 1024
    public var maxIncludeDepth = 64
    public var maxIncludeFiles = 1024
    public var maxArrayLength = 1_000_000
    public var maxObjectDepth = 512
    public static let `default` = LoadOptions()
    public init(includeRoot: String? = nil) { self.includeRoot = includeRoot }
}
