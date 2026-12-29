//! Same API as `error_context.rs` of the canonical runtime, on top of the table
//! of the symmetric executor library.

use std::fmt::{self, Debug, Display};

/// Represents the Component Model `error-context` type.
#[derive(PartialEq, Eq)]
pub struct ErrorContext {
    handle: u32,
}

impl ErrorContext {
    pub fn new(debug_message: &str) -> ErrorContext {
        Self::from_handle(unsafe {
            wit_error_context_new(debug_message.as_ptr(), debug_message.len())
        })
    }

    #[doc(hidden)]
    pub fn from_handle(handle: u32) -> Self {
        Self { handle }
    }

    /// Used for lowering: the receiver owns the returned handle, this one stays
    /// valid until it is dropped.
    #[doc(hidden)]
    pub fn handle(&self) -> u32 {
        unsafe { wit_error_context_clone(self.handle) }
    }

    /// Extract the debug message from a given [`ErrorContext`]
    pub fn debug_message(&self) -> String {
        let mut ret = RetPtr {
            ptr: std::ptr::null_mut(),
            len: 0,
        };
        unsafe {
            wit_error_context_debug_message(self.handle, &mut ret);
            String::from_raw_parts(ret.ptr, ret.len, ret.len)
        }
    }
}

impl Debug for ErrorContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ErrorContext")
            .field("debug_message", &self.debug_message())
            .finish()
    }
}

impl Display for ErrorContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Display::fmt(&self.debug_message(), f)
    }
}

impl std::error::Error for ErrorContext {}

impl Drop for ErrorContext {
    fn drop(&mut self) {
        unsafe { wit_error_context_drop(self.handle) }
    }
}

#[repr(C)]
struct RetPtr {
    ptr: *mut u8,
    len: usize,
}

unsafe extern "C" {
    fn wit_error_context_new(ptr: *const u8, len: usize) -> u32;
    fn wit_error_context_clone(handle: u32) -> u32;
    fn wit_error_context_drop(handle: u32);
    fn wit_error_context_debug_message(handle: u32, ret: &mut RetPtr);
}
