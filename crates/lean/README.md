# wit-bindgen-lean

Lean 4 guest bindings generator for WIT. Lean compiles to C, so this crate
runs the `wit-bindgen-c` generator unchanged for the canonical ABI work and
adds two files:

* `<World>.lean`: Lean types, `@[extern]` declarations for imports and
  `Export.*` signatures for exports.
* `<world>_lean.c`: a C bridge converting between the C structures and Lean
  objects.

```sh
wit-bindgen lean --world my-world --init-module Main wit/
```

Implement an export with `@[export <symbol>]`; the symbol is shown in the doc
comment of each `Export.*` signature:

```lean
@[export lean_exports_w_hello] def hello : W.Export.hello := pure "hello"
```

## Type mapping

| WIT | Lean |
| --- | --- |
| `u8`..`u64`, `s8`..`s64` | `UInt8`..`UInt64`, `Int8`..`Int64` |
| `f32`, `f64` | `Float32`, `Float` |
| `bool`, `char`, `string` | `Bool`, `Char`, `String` |
| `list<u8>`, `list<T>` | `ByteArray`, `Array T` |
| `map<K, V>` | `Array (K × V)` |
| `option<T>`, `result<T, E>` | `Option T`, `Except E T` |
| `tuple<A, B, ..>` | `A × B × ..` |
| `record`, `variant`, `enum` | `structure`, `inductive` |
| `flags` | `structure` with a `bits` field |

Functions are `BaseIO`. Requires Lean 4.36 or newer (the bridge relies on the
erased world token of `BaseIO` in the C ABI).

## Status

Supported: functions, all types in the table, and resources. `async` functions are
bound synchronously by default (the generator forces `--sync=all`): an async import blocks
until it returns and an async export runs to completion, so Lean cannot yield or run
concurrently. A Lean async export therefore cannot be paired with a C runner that expects a
pending subtask (`simple-yield`, `simple-pending-import` only have Lean runners).

With `--async-imports` async imports are instead lowered async (except those listed with
`--sync`): the Lean function starts the call and returns a `Subtask α`. `Subtask.state`, `handle`, `update`, `cancel`, `result` and `drop` mirror the
component-model subtask intrinsics. Join `Subtask.handle` to a `WaitableSet` to wait for
`WaitEvent.subtask`, record its `code` with `Subtask.update`, and once the state is `returned`
read the value with `Subtask.result` (once). A subtask must be dropped after it has finished.

With `--async-exports` async exports are lifted async (except those listed with `--sync`), as
callback-style tasks. The implementation has type `args → (ret : R → BaseIO Unit) → BaseIO Next`:
it starts the task, hands the result over by calling `ret` (at any step), and returns how the
task continues: `Next.exit`, `Next.yieldTo k` or `Next.waitOn set k`, where the continuation
`k : WaitEvent → BaseIO Next` receives the event. `--async-imports` and `--async-exports` can be
combined; the direction that is not selected stays sync.

Imported resources are a `structure` wrapping the handle; constructors, methods
and static functions are `@[extern]` declarations in its namespace (`Foo.new`,
`Foo.method`) and `Foo.drop` must be called explicitly, as Lean has no
destructors. Exported resources are represented by `Foo.Rep := Dynamic` (see
`Dynamic.mk` and `Dynamic.get?`) and live under the `Export` namespace; the
representation is released when the last handle is dropped by the host.
Records and variants that hold a handle of an exported resource compare by
identity (`BEq Dynamic`). Borrowed handles of exported resources are accepted as
parameters of exports, but cannot be passed to imports. A resource that is both imported
and exported by the same world has both a handle (`Foo`, used by imports and by world-level
functions) and a representation (`Export.Foo.Rep`, used by exports of its interface); records
and variants holding such a handle are not supported.

Futures and streams have a low-level, blocking API mirroring the component-model
intrinsics: `Future.new`/`Stream.new`, `FutureReader.read`, `FutureWriter.write`,
`StreamReader.read n`, `StreamWriter.write xs`, `cancel`, `drop`, plus `WaitableSet`
(`new/join/leave/wait/poll/drop`) and `WaitEvent`/`WaitableStatus`. Payloads can be any type
the generator supports (strings, lists, records, options, ...) or none. Items are converted
like function parameters, and `ReadBuf.take` can be called once for payloads that own memory.
Read/write buffers must be kept alive until the operation finishes and then freed with `ReadBuf.release`/`WriteBuf.release`. A future's
status count is always 0 and a reader dropped after a full read makes the write report
`dropped`. Wasmtime traps on same-component bool/char payloads and on dropping a future
writer that never wrote, so those are tested across components.

Fixed-length lists are `Vector T N` (`#v[1, 2, 3]`). Not yet supported (the generator reports an error): error-context.

Building a wasm component additionally needs a wasm build of the Lean runtime,
which no official toolchain provides yet. A spike showed that Lean 4.36's
runtime, `Init` and `Std` build with wasi-sdk (`wasm32-wasip2`, no Emscripten) after a
small patch set, and a Lean-backed component export ran under Wasmtime; async
I/O, libuv and processes are unavailable there, and threads are unavailable unless the
opt-in `--c-target wasm32-wasip3` build (cooperative threads, see the vcpkg README) is used. The test harness
(`crates/test/src/lean.rs`) builds components, using the runtime built by the vcpkg
port in [`tests/vcpkg`](tests/vcpkg/README.md), when it is installed,
`WASI_SDK_PATH` is set and optionally `WASM_OPT` (Binaryen), and
every synchronous runtime test under `tests/runtime` that has a C runner (accessors, demo,
fixed-length-lists, flavorful, lists, many-arguments, map, numbers, records, resource-borrow, strings and variants)
has a Lean implementation (`test.lean`) and a Lean runner (`runner.lean`), and passes in all four
runner/test pairings with C under Wasmtime (accessors need Wasmtime 51 or later). Of the async
tests, `simple-stream`, `simple-stream-payload`, `pending-import`, `cancel-import`,
`future-cancel-read`, `future-cancel-write` and `ping-pong` (also with a Lean test, for callback exports) have Lean runners paired with the C tests, and
`async-import-values` pairs Lean with Lean. `tests/native/run.sh` exercises the
bridge natively against a mock implementation of the imports.
