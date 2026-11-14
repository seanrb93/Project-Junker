//! Fibers: each CPU's translated code keeps its own native stack, as it kept its own 68k stack.
//! A CPU that is waiting for the other one simply switches away in the middle of its call chain.
//! Only one fiber ever runs at a time, and all of them live on one OS thread.
//!
//! Windows has fibers built in. Elsewhere (Linux and Android, x86_64 and ARM64) a switch is a few lines of assembly
//! that save the registers a function call must keep, swap stack pointers and restore the other fiber's.

use std::ffi::c_void;

/// What a new fiber runs. It never returns.
pub type Start = extern "system" fn(*mut c_void);

#[cfg(windows)]
mod imp {
    use super::Start;
    use std::ffi::c_void;

    pub type Fiber = *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ConvertThreadToFiber(param: *mut c_void) -> *mut c_void;
        fn CreateFiber(stack_size: usize, start: Start, param: *mut c_void) -> *mut c_void;
        fn SwitchToFiber(fiber: *mut c_void);
    }

    pub fn adopt_thread() -> Fiber {
        let f = unsafe { ConvertThreadToFiber(std::ptr::null_mut()) };
        assert!(!f.is_null(), "ConvertThreadToFiber failed");
        f
    }

    pub fn create(stack_size: usize, start: Start) -> Fiber {
        let f = unsafe { CreateFiber(stack_size, start, std::ptr::null_mut()) };
        assert!(!f.is_null(), "CreateFiber failed");
        f
    }

    #[inline]
    pub fn switch(to: Fiber) {
        unsafe { SwitchToFiber(to) }
    }
}

#[cfg(all(unix, any(target_arch = "x86_64", target_arch = "aarch64")))]
mod imp {
    use super::Start;
    use std::cell::Cell;
    use std::ffi::c_void;

    /// A fiber is where its stack pointer was saved when it last switched away.
    pub struct Context {
        sp: usize,
    }
    pub type Fiber = *mut Context;

    thread_local! {
        static CURRENT: Cell<Fiber> = const { Cell::new(std::ptr::null_mut()) };
    }

    unsafe extern "C" {
        /// Saves the callee-saved registers on this stack, stores its pointer at `*from`, loads `to` and restores.
        fn snatcher_fiber_switch(from: *mut usize, to: usize);
        /// Where a new fiber begins: calls the start function it finds in a callee-saved register.
        fn snatcher_fiber_start();
        fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut c_void;
        fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
    }

    // Linux and Android share these values.
    const PROT_NONE: i32 = 0;
    const PROT_READ: i32 = 1;
    const PROT_WRITE: i32 = 2;
    const MAP_PRIVATE: i32 = 2;
    const MAP_ANONYMOUS: i32 = 0x20;
    const GUARD: usize = 64 * 1024;

    #[cfg(target_arch = "x86_64")]
    std::arch::global_asm!(
        ".text",
        ".global snatcher_fiber_switch",
        ".type snatcher_fiber_switch,@function",
        "snatcher_fiber_switch:",
        "push rbp",
        "push rbx",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "sub rsp, 8",
        "stmxcsr [rsp]",
        "fnstcw [rsp + 4]",
        "mov [rdi], rsp",
        "mov rsp, rsi",
        "ldmxcsr [rsp]",
        "fldcw [rsp + 4]",
        "add rsp, 8",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbx",
        "pop rbp",
        "ret",
        ".global snatcher_fiber_start",
        ".type snatcher_fiber_start,@function",
        "snatcher_fiber_start:",
        "xor edi, edi",
        "call r12",
        "ud2",
    );

    #[cfg(target_arch = "aarch64")]
    std::arch::global_asm!(
        ".text",
        ".global snatcher_fiber_switch",
        ".type snatcher_fiber_switch,%function",
        "snatcher_fiber_switch:",
        "sub sp, sp, #176",
        "stp x19, x20, [sp, #0]",
        "stp x21, x22, [sp, #16]",
        "stp x23, x24, [sp, #32]",
        "stp x25, x26, [sp, #48]",
        "stp x27, x28, [sp, #64]",
        "stp x29, x30, [sp, #80]",
        "stp d8, d9, [sp, #96]",
        "stp d10, d11, [sp, #112]",
        "stp d12, d13, [sp, #128]",
        "stp d14, d15, [sp, #144]",
        "mrs x9, fpcr",
        "str x9, [sp, #160]",
        "mov x9, sp",
        "str x9, [x0]",
        "mov sp, x1",
        "ldr x9, [sp, #160]",
        "msr fpcr, x9",
        "ldp x19, x20, [sp, #0]",
        "ldp x21, x22, [sp, #16]",
        "ldp x23, x24, [sp, #32]",
        "ldp x25, x26, [sp, #48]",
        "ldp x27, x28, [sp, #64]",
        "ldp x29, x30, [sp, #80]",
        "ldp d8, d9, [sp, #96]",
        "ldp d10, d11, [sp, #112]",
        "ldp d12, d13, [sp, #128]",
        "ldp d14, d15, [sp, #144]",
        "add sp, sp, #176",
        "ret",
        ".global snatcher_fiber_start",
        ".type snatcher_fiber_start,%function",
        "snatcher_fiber_start:",
        "mov x0, #0",
        "blr x19",
        "brk #0",
    );

    pub fn adopt_thread() -> Fiber {
        let f = Box::into_raw(Box::new(Context { sp: 0 }));
        CURRENT.with(|c| c.set(f));
        f
    }

    /// A stack of `stack_size` bytes with an unmapped guard below it, and the registers `snatcher_fiber_switch` will
    /// restore laid out at its top so that the first switch "returns" into `snatcher_fiber_start`.
    pub fn create(stack_size: usize, start: Start) -> Fiber {
        let len = stack_size + GUARD;
        let base = unsafe { mmap(std::ptr::null_mut(), len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0) };
        assert!(base as isize != -1, "no memory for a fiber's stack");
        unsafe { mprotect(base, GUARD, PROT_NONE) };
        let top = (base as usize + len) & !15;
        let frame = initial_frame(start);
        let sp = top - frame.len() * 8;
        for (i, v) in frame.iter().enumerate() {
            unsafe { *((sp + i * 8) as *mut usize) = *v };
        }
        Box::into_raw(Box::new(Context { sp }))
    }

    /// From the stack pointer up: MXCSR and the x87 control word, r15, r14, r13, r12 (the start function), rbx, rbp,
    /// then the return address. After `ret` the stack is 16-byte aligned, as `call` in the start code expects.
    #[cfg(target_arch = "x86_64")]
    fn initial_frame(start: Start) -> Vec<usize> {
        vec![0x037F << 32 | 0x1F80, 0, 0, 0, start as *const () as usize, 0, 0, snatcher_fiber_start as *const () as usize]
    }

    /// x19 (the start function) to x28, x29, x30 (the return address), d8 to d15, FPCR and padding: 176 bytes.
    #[cfg(target_arch = "aarch64")]
    fn initial_frame(start: Start) -> Vec<usize> {
        let mut f = vec![0usize; 22];
        f[0] = start as *const () as usize;
        f[11] = snatcher_fiber_start as *const () as usize;
        f
    }

    #[inline]
    pub fn switch(to: Fiber) {
        let from = CURRENT.with(|c| c.replace(to));
        unsafe { snatcher_fiber_switch(&mut (*from).sp, (*to).sp) };
    }
}

pub use imp::Fiber;

/// Turns the calling thread into a fiber; returns its handle.
pub fn adopt_thread() -> Fiber {
    imp::adopt_thread()
}

/// A new fiber with its own stack; it starts running at the first `switch` to it.
pub fn create(stack_size: usize, start: Start) -> Fiber {
    imp::create(stack_size, start)
}

/// Leaves the running fiber where it is and carries on in `to`.
#[inline]
pub fn switch(to: Fiber) {
    imp::switch(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static STEPS: AtomicUsize = AtomicUsize::new(0);
    static mut HOME: Option<Fiber> = None;
    static mut OTHER: Option<Fiber> = None;

    extern "system" fn other(_: *mut c_void) {
        loop {
            // floating point and deep calls across the switch
            let x = (STEPS.load(Ordering::SeqCst) as f64).sqrt();
            STEPS.fetch_add(1 + (x as usize) * 0, Ordering::SeqCst);
            switch(unsafe { HOME.unwrap() });
        }
    }

    #[test]
    fn fibers_take_turns_on_one_thread() {
        // a thread of its own, as a thread can only be made a fiber once
        std::thread::spawn(|| {
            let home = adopt_thread();
            let f = create(1 << 20, other);
            unsafe {
                HOME = Some(home);
                OTHER = Some(f);
            }
            for i in 1..=1000 {
                let before = 0.5f64 * i as f64;
                switch(unsafe { OTHER.unwrap() });
                assert_eq!(STEPS.load(Ordering::SeqCst), i);
                assert_eq!(before, 0.5 * i as f64);
            }
        })
        .join()
        .unwrap();
    }
}
