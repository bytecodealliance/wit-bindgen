# Lean runtime for WASI

Lean does not ship a wasm build of its runtime that works with WASI components,
so this directory contains the build of the Lean 4.36 runtime (`leanrt`) and
`Init` and `Std` for `wasm32-wasip2` that the `wit-bindgen lean` test suite uses. The
resulting component is single threaded.

```sh
WASI_SDK_PATH=/path/to/wasi-sdk-34 crates/lean/runtime/build.sh /tmp/lean-wasm
export LEAN_WASM_RUNTIME=/tmp/lean-wasm/runtime
```

The same build is also available as a vcpkg overlay port, see
[`tests/vcpkg`](../tests/vcpkg/README.md).

`build.sh` clones Lean `v4.36.0`, applies `lean-wasi.patch` and builds
`libleanrt.a`, `libleanInit.a` and `libleanStd.a` with `CMakeLists.txt` (needs `cmake` and
`ninja`). The output directory also gets the `include/lean` headers.

To link a component, compile the generated bindings, the bridge and your Lean
modules' C output with wasi-sdk (`--target=wasm32-wasip2`, `-fwasm-exceptions`,
`-mexec-model=reactor`), link against the three libraries (add `-Wl,--skip-wit-component` to keep a core module) and `-lunwind` (with
`-L<sdk>/share/wasi-sysroot/lib/wasm32-wasip2/eh`), then convert the legacy
exception handling instructions of wasi-sdk with Binaryen
(`wasm-opt --enable-exception-handling --translate-to-exnref`), as Wasmtime
does not accept them, and finally encode the component. `crates/test/src/lean.rs`
does all of this; run, for example:

```sh
export WASI_SDK_PATH=... WASM_OPT=/path/to/wasm-opt LEAN_WASM_RUNTIME=...
wit-bindgen test --languages lean,c tests/runtime/numbers
```

## Limitations

The patch makes the runtime build for WASI by selecting Lean's existing
no-libuv stubs, removing signal stacks and POSIX stack and RSS queries and
adding a small synchronous replacement for the libuv functions used by file
operations. Processes, threads, networking, asynchronous I/O and temporary
files are not available, and the filesystem wrappers are untested.

## License

The patch and the files in `wasi-compat/` are derived from Lean and are
licensed under the Apache License 2.0 of the Lean project, see `LICENSE-LEAN`.

## Libraries

The runtime provides `Init` and `Std`, which cover the core library and
`Std.HashMap`, `Std.Time` and the like. The `Lean` compiler library (and so
Mathlib, which imports it) is not included: it needs the C++ kernel and
`libleanCore`. Components that only import `Init`/`Std` link as-is.
