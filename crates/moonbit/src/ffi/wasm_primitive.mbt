///|
pub(open) trait Waitable {
  update(Self, code~ : Int32) -> Unit
  cancel(Self) -> Unit

  // when the waitable is dropped, this function is called to free resources
  drop(Self) -> Bool
  done(Self) -> Bool
  handle(Self) -> Int32
}

///|
#derive(Eq)
pub(all) enum SubtaskStatus {
  Starting(Int32)
  Started(Int32)
  Returned(Int32)
  StartCancelled(Int32)
  ReturnCancelled(Int32)
}

///|
pub fn SubtaskStatus::decode(int : Int32) -> SubtaskStatus {
  let handle = int >> 4
  match int & 0xf {
    0 => Starting(handle)
    1 => Started(handle)
    2 => Returned(handle)
    3 => StartCancelled(handle)
    4 => ReturnCancelled(handle)
    _ => panic()
  }
}

///|
pub fn SubtaskStatus::handle(self : Self) -> Int32 {
  match self {
    Starting(handle) => handle
    Started(handle) => handle
    Returned(handle) => handle
    StartCancelled(handle) => handle
    ReturnCancelled(handle) => handle
  }
}

///|
#derive(Eq)
pub(all) enum Event {
  None
  Subtask
  StreamRead
  StreamWrite
  FutureRead
  FutureWrite
  TaskCancel
}

///|
pub fn Event::decode(int : Int32) -> Event {
  match int {
    0 => None
    1 => Subtask
    2 => StreamRead
    3 => StreamWrite
    4 => FutureRead
    5 => FutureWrite
    6 => TaskCancel
    _ => panic()
  }
}

///|
pub fn Event::encode(self : Self) -> Int32 {
  match self {
    None => 0
    Subtask => 1
    StreamRead => 2
    StreamWrite => 3
    FutureRead => 4
    FutureWrite => 5
    TaskCancel => 6
  }
}

///|
#derive(Eq)
pub(all) enum WaitableStatus {
  Completed(Int32)
  Dropped(Int32)
  Cancelled(Int32)
  Blocking
}

///|
let waitable_status_block : Int32 = 0xffff_ffff

///|
pub fn WaitableStatus::decode(int : Int32) -> WaitableStatus {
  if int == waitable_status_block {
    return Blocking
  }
  let amt = int >> 4
  match int & 0xf {
    0 => Completed(amt)
    1 => Dropped(amt)
    2 => Cancelled(amt)
    _ => panic()
  }
}

///|
pub fn WaitableStatus::count(int : Int32) -> Int32 {
  int >> 4
}

///|
#derive(Eq)
pub(all) enum CallbackCode {
  Exit
  Yield
  Wait(Int32)
  Cancel(Int32)
}

///|
pub fn CallbackCode::encode(self : Self) -> Int32 {
  match self {
    Exit => 0
    Yield => 1
    Wait(id) => 2 | (id << 4)
    Cancel(id) => 3 | (id << 4)
  }
}

///|
pub fn CallbackCode::decode(int : Int32) -> CallbackCode {
  let id = int >> 4
  match int & 0xf {
    0 => Exit
    1 => Yield
    2 => Wait(id)
    3 => Cancel(id)
    _ => panic()
  }
}

///|
/// This function is empty, If you want to print debug info, you can hook it in your environment.
pub fn _async_debug(_msg : String) -> Unit {

}

// Component async primitives

///|
pub fn yield_blocking() -> Bool = "$root" "[yield]"

///|
pub fn backpressure_set() -> Int32 = "$root" "[backpressure-set]"

///|
pub fn subtask_cancel(id : Int32) -> Int32 = "$root" "[subtask-cancel]"

///|
pub fn subtask_drop(id : Int32) = "$root" "[subtask-drop]"

///|
pub fn context_set(task : Int32) = "$root" "[context-set-0]"

///|
pub fn context_get() -> Int32 = "$root" "[context-get-0]"

///|
pub fn task_cancel() = "[export]$root" "[task-cancel]"

///|
pub fn waitable_set_new() -> Int32 = "$root" "[waitable-set-new]"

///|
pub fn waitable_set_drop(set : Int32) = "$root" "[waitable-set-drop]"

///|
pub fn waitable_join(waitable : Int32, set : Int32) = "$root" "[waitable-join]"

///|
pub fn waitable_set_wait(set : Int32, result_ptr : Int32) -> Int32 = "$root" "[waitable-set-wait]"

///|
pub fn waitable_set_poll(set : Int32, result_ptr : Int32) -> Int32 = "$root" "[waitable-set-poll]"
