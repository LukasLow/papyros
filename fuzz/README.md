# Fuzzing

Fuzz targets for [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (needs nightly):

```sh
cargo install cargo-fuzz
cd fuzz
cargo +nightly fuzz run parse_and_codegen   # .ppr parser + code generator
cargo +nightly fuzz run compile_sandboxed   # full Typst compile under Options::strict()
cargo +nightly fuzz run expr                # Python-style expressions
cargo +nightly fuzz run fmt                 # formatter (idempotence)
cargo +nightly fuzz run zip                 # .papyros archives
cargo +nightly fuzz run codes               # QR / barcode / matrix generators
cargo +nightly fuzz run zugferd             # e-invoice XML
```

Crashes land in `fuzz/artifacts/<target>/`; reproduce with `cargo +nightly fuzz run <target> <file>`.
