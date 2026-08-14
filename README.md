# SCON

SCON is a strict configuration format with shared conformance fixtures and
multiple language/tooling implementations in one repository.

## Rust

The Rust library is published as `scon-core` and imported as `scon`:

```toml
[dependencies]
scon-core = "0.1"
```

```rust
let value = scon::parse_str("name = \"demo\"").expect("valid SCON");
assert!(matches!(value, scon::Value::Object(_)));
```

## Repository Layout

- `rust/`: Rust workspace for `scon-core`, `scon-cli`, `scon-lsp`, and fuzzing.
- `kotlin/`: Kotlin build root, reusable `scon-core` implementation, and
  serialization adapters.
- `go/`: Go SCON core implementation and reflection-based typed adapter.
- `typescript/`: TypeScript SCON core implementation and Zod adapter.
- `python/`: Python SCON core implementation and dataclass typed adapter.
- `java/`: Java SCON core implementation, reflection mapper, and Jackson adapter.
- `csharp/`: C# SCON core implementation, reflection mapper, and System.Text.Json adapter.
- `swift/`: Swift SCON core implementation and Codable adapter.
- `editors/`: editor integrations and Tree-sitter grammar.
- `tests/conformance/`: language-neutral parse and resolve fixture suite.
- `docs/`: specifications, release notes, and tooling documentation.

## Common Checks

```sh
cd rust
cargo fmt --check
cargo clippy --workspace --exclude scon-fuzz --all-targets -- -D warnings
cargo test --workspace --exclude scon-fuzz
```

```sh
cd kotlin
./gradlew :scon-core:test :scon-kotlinx-serialization:test
./gradlew :idea-plugin:buildPlugin
./gradlew :idea-plugin:verifyPlugin
```

```sh
cd go
go test ./...
go vet ./...
```

```sh
cd typescript
pnpm install --frozen-lockfile
pnpm test
pnpm typecheck
```

```sh
cd python
python -m pytest
```

```sh
cd java
mvn test
```

```sh
cd csharp
dotnet test
```

```sh
cd swift
swift test
```

## License

SCON is available under the [MIT License](LICENSE).
