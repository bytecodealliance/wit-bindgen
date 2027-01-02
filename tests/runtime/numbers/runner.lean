import Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  check "u8" ((← Runner.Numbers.roundtripU8 255) == 255)
  check "s8" ((← Runner.Numbers.roundtripS8 (-128)) == -128)
  check "u16" ((← Runner.Numbers.roundtripU16 65535) == 65535)
  check "s16" ((← Runner.Numbers.roundtripS16 (-32768)) == -32768)
  check "u32" ((← Runner.Numbers.roundtripU32 0xFFFFFFFF) == 0xFFFFFFFF)
  check "s32" ((← Runner.Numbers.roundtripS32 (-2147483648)) == -2147483648)
  check "u64" ((← Runner.Numbers.roundtripU64 0xFFFFFFFFFFFFFFFF) == 0xFFFFFFFFFFFFFFFF)
  check "s64" ((← Runner.Numbers.roundtripS64 (-9223372036854775808)) == -9223372036854775808)
  check "f64" ((← Runner.Numbers.roundtripF64 1.5) == 1.5)
  check "f32" ((← Runner.Numbers.roundtripF32 2.5) == 2.5)
  check "char" ((← Runner.Numbers.roundtripChar 'λ') == 'λ')
  Runner.Numbers.setScalar 42
  check "scalar" ((← Runner.Numbers.getScalar) == 42)

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
