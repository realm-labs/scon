import Foundation

@main
struct Replay {
    static func main() throws {
        let target = CommandLine.arguments.dropFirst().first ?? "parse"
        let data = FileHandle.standardInput.readDataToEndOfFile()
        guard let source = String(data: data, encoding: .utf8) else {
            exit(0)
        }

        switch target {
        case "parse":
            do { _ = try Scon.parseString(source) } catch {}
        default:
            fatalError("unknown fuzz target: \(target)")
        }
    }
}
