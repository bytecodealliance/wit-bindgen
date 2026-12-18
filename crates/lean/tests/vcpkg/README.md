# Lean wasm runtime via vcpkg

Lean does not ship a wasm build of its runtime that works with WASI components, so the
`lean4-wasi` overlay port in `ports/lean4-wasi` builds Lean 4.36's runtime (`leanrt`),
`Init`, `Std`, `leanCore`, `leanJson`, and the compiler's C++ support library `leanCpp`
with wasi-sdk. The `wit-bindgen lean` test suite links
components against it; the components are single threaded.

```
export WASI_SDK_PATH=/path/to/wasi-sdk     # wasi-sdk 34 or newer
cd crates/lean/tests/vcpkg
vcpkg install --triplet wasm32-wasip2 --x-install-root=vcpkg_installed
```

`wit-bindgen test` finds `vcpkg_installed/wasm32-wasip2` automatically.

The port downloads Lean `v4.36.0`, applies `lean-wasi.patch`, `erased-world.patch`,
and `wasi-interpreter.patch`,
and builds the libraries with the
`CMakeLists.txt` next to it (the triplet is in `triplets/`). The patch selects Lean's existing
no-libuv stubs, removes signal stacks and POSIX stack and RSS queries, and adds a small
synchronous replacement (`wasi-compat/`) for the libuv functions used by file operations.
It also selects the 32-bit static scalar-literal layout by pointer width, so boxed
`UInt64` constants retain their high bits on WASI as well as Emscripten.
The interpreter uses its IR path instead of optional native symbol lookup: WASI
components have no dynamic linker. Dynamic libraries and dynamically resolved
external functions are unavailable.
Processes, threads, networking, asynchronous I/O and temporary files are not available, and
the filesystem wrappers are untested.

`crates/test/src/lean.rs` compiles the generated bindings, the bridge and the Lean modules' C
output with wasi-sdk (`--target=wasm32-wasip2`, `-fwasm-exceptions`, `-mexec-model=reactor`),
links the three libraries and `-lunwind`, converts the legacy exception handling instructions
with Binaryen (`wasm-opt --enable-exception-handling --translate-to-exnref`), as Wasmtime does
not accept them, and encodes the component.

## Preview 1 compatibility (`wasm32-wasip1`)

```sh
vcpkg install --triplet wasm32-wasip1 --x-install-root=vcpkg_installed
```

This triplet uses `share/cmake/wasi-sdk-p1.cmake` and the same single-threaded
runtime. Consumers link `wasi-emulated-mman` and `wasi-emulated-getpid` when
using `leanCpp`. It produces Preview 1 core modules, which can be adapted to
Preview 2 components. lean-bindgen uses this path for Wizer preinitialization
and its Java host.

Preview 1 deliberately has no C++ exception catching: attempted C++ throws
print a diagnostic and terminate. Lean `IO` errors and `Except` results are
unaffected. This profile avoids Wasm exception instructions unsupported by
Wizer 11.0.3; it does not change the Preview 2/3 exception profiles.

## Threads (`wasm32-wasip3`)

The default `wasm32-wasip2` runtime is single threaded. Installing the `wasm32-wasip3` triplet
instead builds the runtime with threads (`Task`, `IO.asTask`) on wasi-sdk's experimental
cooperative-threads sysroot (`share/wasi-sysroot/experimental-coop-threads`), where threads switch
only at blocking points:

```sh
vcpkg install --triplet wasm32-wasip3 --x-install-root=vcpkg_installed
wit-bindgen test --languages lean --c-target wasm32-wasip3 --runner ./wasmtime-p3.sh tests/runtime
```

where the runner runs `wasmtime -Wcomponent-model-async,component-model-threading -Sp3 "$@"`.

`wit-bindgen lean --generate-threading-helpers` additionally binds the component-model thread
builtins as `<World>.Thread` (`index`, `yield`, `spawn`, `suspend`, `resumeLater`, and the
`suspendThenResume`/`yieldThenResume`/`suspendThenPromote`/`yieldThenPromote` switches). Run
them with `-Wcomponent-model-async,component-model-threading -Sp3`; see
`crates/lean/tests/threads`. `Thread.spawn` uses `pthread_create`, because only libc sets up the
stack and thread-local storage of a new thread.
