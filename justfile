webref_version := "3.86.0"
wasm_tools := env("WASM_TOOLS", "wasm-tools")

# Download the @webref/idl corpus into webidl/webref.
fetch-webref version=webref_version:
    rm -rf webidl/webref && mkdir -p webidl/webref
    curl -sSfL https://registry.npmjs.org/@webref/idl/-/idl-{{version}}.tgz | tar xz -C webidl/webref --strip-components=1 --include='package/*.idl'

# Generate WIT for a global from the webref corpus, e.g. `just generate Window`.
generate global="Window" *args:
    mkdir -p out
    cargo run -q --release -p webidl-wit -- webidl/webref --global {{global}} -o out/{{global}}.wit {{args}}

# Check the generated WIT with wit-parser and wasmparser. Needs a wasm-tools
# with getter/setter support; resource subtyping is stripped.
validate global="Window":
    mkdir -p out
    cargo run -q --release -p webidl-wit -- webidl/webref --global {{global}} --no-subtyping -o out/{{global}}.nosub.wit
    {{wasm_tools}} component wit out/{{global}}.nosub.wit --wasm -o out/{{global}}.nosub.wasm
    {{wasm_tools}} validate --features all out/{{global}}.nosub.wasm

# Run tests. `just bless` updates the fixture snapshots.
test:
    cargo test --workspace

bless:
    BLESS=1 cargo test -p webidl-wit --test fixtures
