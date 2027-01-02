# wit-bindgen-lean

Lean 4 guest bindings generator for WIT. Lean compiles to C, so this crate
runs the `wit-bindgen-c` generator unchanged for the canonical ABI work and
adds three files:

* `<World>.lean`: Lean types, `@[extern]` declarations for imports and
  `Export.*` signatures for exports.
* `<world>_lean.c`: a C bridge converting between the C structures and Lean
  objects.
* `<world>.abi.lean`: standalone Lean proofs for the bridge's constructor plans.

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

## ABI verification

The private [`abi` module](src/abi.rs) owns scalar boxing operations, constructor
access plans and sequence storage plans. The bridge emits C allocation/access
operations from these plans and includes the same plans in `<world>.abi.lean`,
together with the self-contained
[proof model](src/abi/Model.lean). Check each generated certificate with:

```sh
lean -DwarningAsError=true my_world.abi.lean
```

The Lean kernel checks:

* Abstract scalar boxing/unboxing round trips and that immediate tags fit on
  32- and 64-bit targets.
* The primitive representation table: every WIT primitive uses a Lean/C scalar of
  the same width. Signed integers round-trip through their two's-complement bits
  (all in-range values, sign included), `bool` lowers canonically to 0/1, and
  `char` lifting is total exactly on Unicode scalar values.
* Flags: each emitted plan's Lean and C integers hold every flag bit, and packing
  then lifting preserves each bit.
* Enum and variant tags: the Lean width follows the compiler's rule (`uint8_t`
  below 256 cases, then `uint16_t`, then `uint32_t`; one case is boxed), every
  case fits the C discriminant, and payload constructors stay within Lean's
  maximum constructor tag (243).
* Each emitted constructor plan's field permutation and inverse, accessor widths,
  object slots, stable width-descending scalar order, relative alignment,
  non-overlap and bounds. The kernel decides a linear condition on adjacent slots,
  proved to imply the pairwise properties, over plan tables packed into natural
  numbers, so certificates for the largest constructors Lean accepts (1023 scalar
  bytes or 255 objects) check in seconds.
* Executable reads/writes in a byte-addressed memory model with separate opaque
  object slots: loading after executing a valid constructor plan preserves every
  field's byte payload or object reference, including source-field reordering.
  Disjoint accesses cannot interfere. Physical offsets (object slots followed by
  the scalar area) are disjoint and lie inside the size passed to
  `lean_alloc_ctor`, and scalar areas stay within Lean's 1023-byte limit.
* Sequence storage selection (`ByteArray` versus boxed `Array`), indexed access
  bounds and read-after-write preservation for arbitrary lengths, including zero.
  Fixed-length lists use their declared length. Map entries use certified
  two-object constructor plans for key and value.
* Compositional value-codec laws for lists, fixed-length vectors, pairs, options,
  sums/results and ordered map entries. These combinators can nest records,
  lists and maps arbitrarily, provided each child codec satisfies its contract.
  Sequence conversion preserves length, element order and index values. Map
  conversion preserves the key sequence, so distinct keys stay distinct.

These are **not end-to-end proofs of the emitted C**. The C emitter, WIT-to-Lean
representation selection, Lean compiler/runtime and C compiler remain trusted.
The model does not prove actual C heap accesses, machine-size arithmetic,
allocation, reference counting, ownership of strings/lists/resources, string
transcoding or async protocols. Typed scalar serialization into bytes and the
runtime accessor/bulk-copy implementations are trusted. Object references are
opaque in the memory model; nested value correctness is expressed through child
codec contracts, not a proof that the emitted converter call graph or constructor
tag dispatch implements those compositions. The case-to-constructor-tag mapping is
the identity because constructors are declared in WIT order; this is trusted.
Maps are modeled as ordered entries; key uniqueness is preserved, not checked.
Also trusted: host `char` values are Unicode scalar values (the canonical ABI
guarantees this), Lean `Bool` values are 0 or 1 at runtime, and C signed/unsigned
casts are two's complement. Float payloads are modeled as
bits; this does not assert preservation of NaN payloads through Lean evaluation
or the canonical ABI.

The test harness automatically checks certificates with warnings treated as
errors (so `sorry` is rejected). The certificate tests also deliberately corrupt
offsets, inverse permutations, scalar accessor widths, sequence storage, a
primitive representation, an enum width, a payload constructor tag and a flags
width, and require proof rejection:

```sh
cargo test -p wit-bindgen-lean --test abi -- --include-ignored
```

Tests for the constructor spill, tag and scalar-size limits run without external
tools. Certificate tests
are ignored by default because they require Lean 4.36 or newer; `--include-ignored`
enables them explicitly. On 64-bit Linux, this also runs a C↔Lean compiler
conformance probe (requiring `cc`), then corrupts an emitted C load width and
requires the independent oracle to detect it. On Unix, a prototype test compiles
the generated Lean bindings with Lean's compiler and requires the bridge to
compile against Lean's own C prototypes for every import and export. Its
fixture covers enum, flags and tag width boundaries and every primitive, and it
checks that the previous `uint8_t` spelling for 256-case enums is rejected. Native C is compiled with `-fPIC`
to avoid ELF copy relocations for global data imported from Lean's shared runtime.
The tests use the shared Rust test helpers and retain artifacts under the Cargo
target directory for debugging.
[`lean-abi`](../../tests/runtime/lean-abi) independently constructs and inspects
mixed-layout records, boxed scalars, byte/signed-byte/bool lists, fixed-length
lists, lists of records, maps containing optional scalar lists and nested lists,
including empty inner collections, in both languages. The runtime harness
tests all C/Lean pairings on wasm32, including `wasm32-wasip3` in CI. These tests
detect compiler/runtime disagreement that semantic round-trip proofs alone
cannot catch. They are conformance evidence, not memory-safety proofs.

The generator rejects shapes the Lean compiler rejects or the bridge does not
support: records with more than 255 object fields (Lean uses spill constructors,
not yet implemented), constructors with more than 1023 bytes of scalar fields,
and variants with a payload in case 244 or later.

Bugs found by this work: 256-case enums were bridged as `uint8_t`, while Lean
uses `uint16_t`. Oversized scalar records and late payload cases used to surface
only as Lean compiler errors and are now rejected by the generator with a clear
message.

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

Fixed-length lists are `Vector T N` (`#v[1, 2, 3]`).

An `error-context` is an `ErrorContext` structure wrapping the handle, declared when the
world uses one, with `ErrorContext.new message`, `debugMessage` and `drop`. Every handle
received, as an export parameter or an import result, is new and owned by the receiver.
Passing one to an import or returning one from an export copies it, so the sender keeps its
own handle, and each handle must be dropped explicitly.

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
`async-import-results` pairs Lean with Lean and checks Lean task spawning. `tests/native/run.sh` exercises the
bridge natively against a mock implementation of the imports.
