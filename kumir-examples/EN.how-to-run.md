# Run from the repository root using the pinned Rust toolchain

```bash
cargo run --locked --bin kumir3-interpreter -- examples/test_integration.kum
cargo run --locked --bin kumir3-tui -- examples/test_integration.kum
cargo test --locked -p kumir3-interpreter --test corpus
```

[examples](../examples/) · [KITE](../arch/kite/README.md)
