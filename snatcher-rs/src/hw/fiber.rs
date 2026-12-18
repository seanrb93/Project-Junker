//! Windows fibers: each CPU's translated code keeps its own native stack, as it kept its own 68k stack.
//! A CPU that is waiting for the other one simply switches away in the middle of its call chain.
//! Only one fiber ever runs at a time, and all of them live on one OS thread.

use std::ffi::c_void;

pub type Fiber = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn ConvertThreadToFiber(param: *mut c_void) -> *mut c_void;
    fn CreateFiber(stack_size: usize, start: extern "system" fn(*mut c_void), param: *mut c_void) -> *mut c_void;
    fn SwitchToFiber(fiber: *mut c_void);
}

/// Turns the calling thread into a fiber; returns its handle.
pub fn adopt_thread() -> Fiber {
    let f = unsafe { ConvertThreadToFiber(std::ptr::null_mut()) };
    assert!(!f.is_null(), "ConvertThreadToFiber failed");
    f
}

/// A new fiber with its own stack; it starts running at the first `switch` to it.
pub fn create(stack_size: usize, start: extern "system" fn(*mut c_void)) -> Fiber {
    let f = unsafe { CreateFiber(stack_size, start, std::ptr::null_mut()) };
    assert!(!f.is_null(), "CreateFiber failed");
    f
}

/// The running fiber. (`GetCurrentFiber` is an inline in the Windows headers: the fiber pointer is at gs:[0x20].)
#[inline]
pub fn current() -> Fiber {
    let f: *mut c_void;
    unsafe { std::arch::asm!("mov {}, gs:[0x20]", out(reg) f, options(nostack, readonly, preserves_flags)) };
    f
}

#[inline]
pub fn switch(to: Fiber) {
    unsafe { SwitchToFiber(to) }
}
