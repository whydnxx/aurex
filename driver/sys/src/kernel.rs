//! What the bindings lack for a driver, and checks that they match Windows.

use core::{ffi::c_void, mem::offset_of};

use windows_sys::{
    Wdk::Foundation::{DEVICE_OBJECT, DRIVER_OBJECT, IO_STACK_LOCATION, IRP, IRP_3, IRP_3_0, KMUTANT, SECURITY_SUBJECT_CONTEXT},
    Win32::Foundation::UNICODE_STRING,
};

// The compiler calls these by name.
#[allow(dead_code)]
#[link(name = "ntoskrnl.exe", kind = "raw-dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn memcpy(to: *mut c_void, from: *const c_void, n: usize) -> *mut c_void;
    fn memset(to: *mut c_void, value: i32, n: usize) -> *mut c_void;
    fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> i32;
}

/// The layouts of 64-bit Windows, which have not changed since Vista. A wrong one would corrupt
/// the kernel's memory, so the build stops instead.
const _: () = {
    assert!(size_of::<DRIVER_OBJECT>() == 0x150);
    assert!(offset_of!(DRIVER_OBJECT, DriverUnload) == 0x68);
    assert!(offset_of!(DRIVER_OBJECT, MajorFunction) == 0x70);
    assert!(size_of::<KMUTANT>() == 0x38);
    assert!(offset_of!(DEVICE_OBJECT, DeviceExtension) == 0x40);
    assert!(size_of::<IRP>() == 0xD0);
    assert!(offset_of!(IRP, AssociatedIrp) == 0x18);
    assert!(offset_of!(IRP, IoStatus) == 0x30);
    assert!(offset_of!(IRP, Tail) + offset_of!(IRP_3, Overlay) + offset_of!(IRP_3_0, Anonymous2) + 0x10 == 0xB8);
    assert!(size_of::<IO_STACK_LOCATION>() == 0x48);
    assert!(offset_of!(IO_STACK_LOCATION, Parameters) == 0x08);
    assert!(offset_of!(IO_STACK_LOCATION, DeviceObject) == 0x28);
    assert!(size_of::<SECURITY_SUBJECT_CONTEXT>() == 0x20);
};

/// A string constant in the form the kernel wants. `N` counts the characters without a final NUL.
pub struct Name<const N: usize>([u16; N]);

impl<const N: usize> Name<N> {
    pub const fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        assert!(bytes.len() == N);
        let mut out = [0; N];
        let mut i = 0;
        while i < N {
            assert!(bytes[i].is_ascii());
            out[i] = bytes[i] as u16;
            i += 1;
        }
        Self(out)
    }

    pub fn get(&'static self) -> UNICODE_STRING {
        let bytes = (2 * N) as u16;
        UNICODE_STRING { Length: bytes, MaximumLength: bytes, Buffer: self.0.as_ptr().cast_mut() }
    }
}

/// Reads one of the processor's I/O ports.
///
/// # Safety
/// Reading some ports changes the hardware. The caller must know the port.
pub unsafe fn inb(port: u16) -> u8 {
    let value;
    // SAFETY: the instruction only touches these two registers.
    unsafe { core::arch::asm!("in al, dx", out("al") value, in("dx") port, options(nomem, nostack, preserves_flags)) };
    value
}

/// Writes one of the processor's I/O ports.
///
/// # Safety
/// The caller must know what the port does.
pub unsafe fn outb(port: u16, value: u8) {
    // SAFETY: the instruction only touches these two registers.
    unsafe { core::arch::asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags)) };
}
