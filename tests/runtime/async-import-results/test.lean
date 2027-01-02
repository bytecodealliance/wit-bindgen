--@ args = '--rename my:test/i=test'
import Test
open Test

@[export lean_exports_test_echo] def echo : I.Export.echo := fun s => pure (s ++ "!")

@[export lean_exports_test_make_point] def makePoint : I.Export.makePoint := fun x y =>
  pure { x, y, label := s!"({x}, {y})" }

@[export lean_exports_test_words] def words : I.Export.words := fun all => do
  let (reader, writer) ← (Stream.new : BaseIO (StreamReader String × StreamWriter String))
  let _ ← Task.spawn fun _ => do
    let (st, buf) ← writer.write #["a", "bb", "ccc"]
    if st.isBlocked then
      let set ← WaitableSet.new
      set.join writer.handle
      let ev ← set.wait
      WaitableSet.leave writer.handle
      set.drop
      if ev.status.state != .completed then
        return
    buf.release
    writer.drop
  pure reader
