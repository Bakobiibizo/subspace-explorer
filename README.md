# Subspace Explorer

A safe, read-only command-line and terminal explorer for Substrate-compatible
chains. It retrieves actual node identity, finalized height, advertised RPC
methods, and typed SCALE runtime metadata. It never needs a wallet or funds.

## Install

Rust 1.78 or newer is supported.

```bash
cargo install --path .
```

## Usage

The default endpoint is a local node at `ws://127.0.0.1:9944`. Remote
unencrypted WebSocket endpoints are rejected; use `wss://` in production.

```bash
subspace-explorer --endpoint wss://rpc.polkadot.io info
subspace-explorer --endpoint wss://rpc.polkadot.io --output json pallets
subspace-explorer --endpoint wss://rpc.polkadot.io methods
subspace-explorer --endpoint wss://rpc.polkadot.io --output json \
  rpc chain_getHeader --params '[]'
subspace-explorer --endpoint ws://127.0.0.1:9944 tui
```

`SUBSPACE_EXPLORER_ENDPOINT` can supply the endpoint. Every connection and RPC
call has a timeout (`--timeout`, 10 seconds by default). Raw RPC only permits
known read-only namespaces. Calls outside that allowlist require the conspicuous
`rpc --allow-unsafe` opt-in; Subspace Explorer never signs transactions.

Use `--output table` for people and `--output json` for scripts. Run
`subspace-explorer --help` for the complete interface.

## Compatibility and development

Runtime metadata is decoded dynamically, so different Substrate runtimes do
not require rebuilding generated bindings. CI is network-independent and needs
no wallet. An optional live, read-only smoke test is:

```bash
cargo run -- --endpoint "$SUBSTRATE_RPC_URL" --output json info
```

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

Licensed under MIT.
