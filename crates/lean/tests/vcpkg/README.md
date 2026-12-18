# Lean wasm runtime via vcpkg

Builds the wasm32-wasip2 Lean runtime that `LEAN_WASM_RUNTIME` must point at
(see `crates/lean/runtime/README.md`). It wraps the same recipe as
`crates/lean/runtime/build.sh`.

```
export WASI_SDK_PATH=/path/to/wasi-sdk     # wasi-sdk 34 or newer
cd crates/lean/tests/vcpkg
vcpkg install --triplet wasm32-wasip2 --x-install-root=vcpkg_installed
export LEAN_WASM_RUNTIME=$PWD/vcpkg_installed/wasm32-wasip2
```

The overlay port is in `ports/lean4-wasi`, the triplet in `triplets/`.

`wit-bindgen test` finds `vcpkg_installed/wasm32-wasip2` automatically; set
`LEAN_WASM_RUNTIME` to use a different runtime build.
