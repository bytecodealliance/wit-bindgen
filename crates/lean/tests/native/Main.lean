import W
open W.I

@[export lean_exports_w_hello] def hello : W.Export.hello := pure "héllo"

@[export lean_exports_test_lt_i_num] def num : W.I.Export.num :=
  fun a b c d => pure (a.toFloat + b.toFloat + c.toNat.toFloat + (if d then 1000 else 0))

@[export lean_exports_test_lt_i_echo] def echo : W.I.Export.echo :=
  fun p v c f l o r t b => do
    let vs := match v with | .a => "a" | .b n => s!"b{n}" | .c s => s!"c{s}" | .d q => s!"d{q.x}{q.y}{q.name}"
    let cs := match c with | .r => "r" | .g => "g" | .b => "b"
    let os := match o with | some n => s!"{n}" | none => "-"
    let rs := match r with | .ok n => s!"ok{n}" | .error e => s!"err{e}"
    let ts := s!"{t.1}{t.2.1}{t.2.2}"
    pure { x := p.x + 1, y := p.y - 1,
           name := s!"{p.name}|{vs}|{cs}|{f.bits}|{l}|{os}|{rs}|{ts}|{b.size}" }

@[export lean_test_call_import] def callImport : BaseIO String := do
  let n ← W.I.num (-3) 1.5 'a' true
  let q ← W.I.echo ⟨7, -2, "in"⟩ (.d ⟨1,2,"z"⟩) .g (Fl.f0 ||| Fl.f2) #["p","q"] none (.error "bad") (9, "t", 2.5) (ByteArray.mk #[1,2,3])
  pure s!"{n} {q.x} {q.y} {q.name}"

@[export lean_exports_test_lt_i_mp] def mp : W.I.Export.mp :=
  fun m => pure (m.map fun (k, v) => (v, k ++ "!"))

@[export lean_test_call_mp] def callMp : BaseIO String := do
  let r ← W.I.mp #[("a", 1), ("b", 2)]
  pure (String.intercalate "," (r.toList.map fun (k, v) => s!"{k}={v}"))

structure Total where
  total : IO.Ref UInt32
  deriving Nonempty

instance : TypeName Total := unsafe TypeName.mk _ `Total

def mkAcc (n : UInt32) : BaseIO W.Re.Export.Acc.Rep := do
  pure (Dynamic.mk (Total.mk (← IO.mkRef n)))

def withAcc (d : W.Re.Export.Acc.Rep) (f : IO.Ref UInt32 → BaseIO UInt32) : BaseIO UInt32 :=
  match d.get? Total with
  | some t => f t.total
  | none => pure 0

@[export lean_exports_test_lt_re_constructor_acc] def accNew : W.Re.Export.Acc.new := mkAcc

@[export lean_exports_test_lt_re_method_acc_add] def accAdd : W.Re.Export.Acc.add :=
  fun self n => withAcc self fun r => r.modifyGet fun t => (t + n, t + n)

@[export lean_exports_test_lt_re_mk] def reMk : W.Re.Export.mk_ := mkAcc

@[export lean_exports_test_lt_re_peek] def rePeek : W.Re.Export.peek :=
  fun a => withAcc a (·.get)

@[export lean_exports_test_lt_re_consume] def reConsume : W.Re.Export.consume :=
  fun a => withAcc a (·.get)

@[export lean_test_call_res] def callRes : BaseIO String := do
  let c ← W.Ri.Cnt.new 10
  let a ← c.bump 5
  let d ← W.Ri.Cnt.make 3
  let t ← W.Ri.twice c
  c.drop
  d.drop
  pure s!"{a} {t} {c == d}"
