--@ wasmtime-flags = '-Wcomponent-model-error-context'
import Runner
open Runner.I

def body : IO Unit := do
  let e ← make "hello"
  let m ← message { value := e }
  -- Passing `e` copied it, so the runner still owns its handle.
  e.drop
  -- The debug message is up to the host, but is expected to contain the message.
  unless m.length > 0 do throw (IO.userError "empty debug message")

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
