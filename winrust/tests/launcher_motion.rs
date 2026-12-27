//! Exercise the actual presenter and native GDI without starting the privileged launcher.
#![allow(dead_code, unsafe_op_in_unsafe_fn)]
use std::{cell::{Cell, RefCell}, ptr::{null, null_mut}};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

thread_local! {
    static HOVER: Cell<Option<usize>> = const { Cell::new(None) };
    static SETTINGS: Cell<Option<usize>> = const { Cell::new(None) };
    static PAGE: Cell<u8> = const { Cell::new(0) };
    static UPD_ONLY: Cell<bool> = const { Cell::new(false) };
    static DIALOG: RefCell<Option<()>> = const { RefCell::new(None) };
}
#[path = "../src/ui/present.rs"]
mod present;
