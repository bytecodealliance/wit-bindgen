//! `error-context` for the symmetric ABI.
//!
//! The canonical ABI represents an error-context as a 32 bit index into the
//! handle table of a component instance. Symmetric components share one table
//! for the whole process, it lives here because this library is loaded only
//! once.
//!
//! Passing an error-context to another component gives it a handle of its own,
//! the sender keeps (and has to drop) the original one. So lowering calls
//! `wit_error_context_clone`.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

#[derive(Default)]
struct Table {
    messages: HashMap<u32, Arc<[u8]>>,
    last: u32,
}

impl Table {
    fn insert(&mut self, message: Arc<[u8]>) -> u32 {
        // zero is never a valid handle
        loop {
            self.last = self.last.wrapping_add(1);
            if self.last != 0 && !self.messages.contains_key(&self.last) {
                break;
            }
        }
        self.messages.insert(self.last, message);
        self.last
    }

    fn get(&self, handle: u32) -> Arc<[u8]> {
        self.messages
            .get(&handle)
            .expect("invalid error-context handle")
            .clone()
    }
}

static TABLE: Mutex<Option<Table>> = Mutex::new(None);

fn with_table<R>(f: impl FnOnce(&mut Table) -> R) -> R {
    let mut guard: MutexGuard<Option<Table>> = TABLE.lock().unwrap();
    f(guard.get_or_insert_with(Table::default))
}

#[repr(C)]
pub struct Message {
    ptr: *mut u8,
    len: usize,
}

/// # Safety
/// `ptr` has to point to `len` readable bytes (it is ignored if `len` is zero)
#[no_mangle]
pub unsafe extern "C" fn wit_error_context_new(ptr: *const u8, len: usize) -> u32 {
    let message: Arc<[u8]> = if len == 0 {
        Arc::new([])
    } else {
        unsafe { std::slice::from_raw_parts(ptr, len) }.into()
    };
    with_table(|t| t.insert(message))
}

/// A new handle for the same error-context
#[no_mangle]
pub extern "C" fn wit_error_context_clone(handle: u32) -> u32 {
    with_table(|t| {
        let message = t.get(handle);
        t.insert(message)
    })
}

/// The message is allocated by `malloc`, the caller has to free it if it isn't
/// empty.
///
/// # Safety
/// `ret` has to be valid for writing
#[no_mangle]
pub unsafe extern "C" fn wit_error_context_debug_message(handle: u32, ret: *mut Message) {
    let message = with_table(|t| t.get(handle));
    let len = message.len();
    // dangling but not null, as expected by Rust's `String`
    let mut ptr = std::ptr::NonNull::<u8>::dangling().as_ptr();
    if len != 0 {
        ptr = unsafe { libc::malloc(len) }.cast();
        assert!(!ptr.is_null(), "out of memory");
        unsafe { std::ptr::copy_nonoverlapping(message.as_ptr(), ptr, len) };
    }
    unsafe { ret.write(Message { ptr, len }) };
}

#[no_mangle]
pub extern "C" fn wit_error_context_drop(handle: u32) {
    let removed = with_table(|t| t.messages.remove(&handle));
    assert!(removed.is_some(), "invalid error-context handle");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_are_independent() {
        let a = unsafe { wit_error_context_new(b"hello".as_ptr(), 5) };
        let b = wit_error_context_clone(a);
        assert_ne!(a, b);
        wit_error_context_drop(a);
        let mut msg = Message {
            ptr: std::ptr::null_mut(),
            len: 0,
        };
        unsafe { wit_error_context_debug_message(b, &mut msg) };
        assert_eq!(
            unsafe { std::slice::from_raw_parts(msg.ptr, msg.len) },
            b"hello"
        );
        unsafe { libc::free(msg.ptr.cast()) };
        wit_error_context_drop(b);
    }
}
