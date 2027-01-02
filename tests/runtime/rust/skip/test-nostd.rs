//@ args = '--skip foo --std-feature'

#![no_std]

include!(env!("BINDINGS"));

struct Test;

export!(Test);

impl exports::exports::Guest for Test {
    fn bar() {}
}

#[cfg_attr(target_arch = "wasm32", unsafe(export_name = "exports#foo"))]
#[cfg_attr(not(target_arch = "wasm32"), unsafe(export_name = "exportsX00foo"))]
pub extern "C" fn foo() {}
