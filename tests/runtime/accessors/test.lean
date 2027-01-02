--@ wasmtime-flags = '-Wcomponent-model-accessors'
import Test
open Test.I

initialize counter : IO.Ref UInt32 ← IO.mkRef 0
initialize bounded : IO.Ref UInt32 ← IO.mkRef 0
initialize maxSize : IO.Ref UInt64 ← IO.mkRef 1024

structure Blob where
  contents : ByteArray
  position : IO.Ref UInt64
  label : IO.Ref String

instance : Nonempty Blob := ⟨⟨ByteArray.empty, Classical.choice inferInstance, Classical.choice inferInstance⟩⟩
instance : TypeName Blob := unsafe TypeName.mk _ `Blob

-- Only handles created by `newBlob` reach the methods.
def withBlob [Inhabited α] (d : Dynamic) (f : Blob → BaseIO α) : BaseIO α :=
  match d.get? Blob with
  | some b => f b
  | none => pure default

@[export lean_exports_test_accessors_i_get_counter] def getCounter : Export.getCounter := counter.get
@[export lean_exports_test_accessors_i_set_counter] def setCounter : Export.setCounter := counter.set
@[export lean_exports_test_accessors_i_get_read_only] def getReadOnly : Export.getReadOnly := pure "read only"
@[export lean_exports_test_accessors_i_get_bounded] def getBounded : Export.getBounded := bounded.get
@[export lean_exports_test_accessors_i_set_bounded] def setBounded : Export.setBounded := fun v =>
  if v > 100 then pure (.error s!"{v} is out of bounds")
  else do bounded.set v; pure (.ok ())

@[export lean_exports_test_accessors_i_constructor_blob] def newBlob : Export.Blob.new := fun init => do
  let p ← IO.mkRef 0
  let l ← IO.mkRef ""
  pure (Dynamic.mk (Blob.mk init p l))
@[export lean_exports_test_accessors_i_method_blob_contents] def blobContents : Export.Blob.contents :=
  fun s => withBlob s fun b => pure b.contents
@[export lean_exports_test_accessors_i_method_get_blob_position] def blobGetPosition : Export.Blob.getPosition :=
  fun s => withBlob s fun b => b.position.get
@[export lean_exports_test_accessors_i_method_set_blob_position] def blobSetPosition : Export.Blob.setPosition :=
  fun s v => withBlob s fun b => b.position.set v
@[export lean_exports_test_accessors_i_method_get_blob_label] def blobGetLabel : Export.Blob.getLabel :=
  fun s => withBlob s fun b => b.label.get
@[export lean_exports_test_accessors_i_method_set_blob_label] def blobSetLabel : Export.Blob.setLabel :=
  fun s v => withBlob s fun b =>
    if v.isEmpty then pure (.error "label must not be empty")
    else do b.label.set v; pure (.ok ())
@[export lean_exports_test_accessors_i_static_get_blob_max_size] def blobGetMax : Export.Blob.getMaxSize := maxSize.get
@[export lean_exports_test_accessors_i_static_set_blob_max_size] def blobSetMax : Export.Blob.setMaxSize :=
  fun v => if v == 0 then pure (.error "max size must be nonzero")
    else do maxSize.set v; pure (.ok ())
