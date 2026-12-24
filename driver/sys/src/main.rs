//! The part of the driver that talks to Windows. What it may do to the hardware is decided in
//! `aurex-lights-core`; this only checks who is asking and passes requests on.
#![no_std]
#![no_main]

mod kernel;

use core::{
    ffi::c_void,
    ptr::{null, null_mut},
};

use aurex_lights_core::{
    Error, request::Lights,
    security::ADMINS_ONLY,
    smbus::{self, Hardware, Reg},
};
use kernel::{Name, inb, outb};
use windows_sys::{
    Wdk::{
        Foundation::{DEVICE_OBJECT, DRIVER_OBJECT, IRP, KMUTANT, SECURITY_SUBJECT_CONTEXT},
        Storage::FileSystem::{ObOpenObjectByPointer, SeTokenIsAdmin},
        System::SystemServices::{
            Executive, HalGetBusDataByOffset, IoCreateDevice, IoCreateSymbolicLink, IoDeleteDevice, IoDeleteSymbolicLink,
            IofCompleteRequest, KeInitializeMutex, KeReleaseMutex, KeStallExecutionProcessor, KeWaitForSingleObject,
            MmGetSystemRoutineAddress, MmMapIoSpaceEx, MmUnmapIoSpace, ObCloseHandle, PCIConfiguration, SeCaptureSubjectContext, SeLockSubjectContext,
            SeReleaseSubjectContext, SeUnlockSubjectContext,
        },
    },
    Win32::Foundation::{
        HANDLE, NTSTATUS, STATUS_ACCESS_DENIED, STATUS_BUFFER_TOO_SMALL, STATUS_DEVICE_NOT_READY, STATUS_INSUFFICIENT_RESOURCES,
        STATUS_INVALID_PARAMETER, STATUS_IO_DEVICE_ERROR, STATUS_IO_TIMEOUT, STATUS_NO_SUCH_DEVICE, STATUS_NOT_SUPPORTED,
        STATUS_SUCCESS, UNICODE_STRING,
    },
};

static DEVICE_NAME: Name<25> = Name::new(r"\Device\AurexMemoryLights");
static LINK_NAME: Name<29> = Name::new(r"\DosDevices\AurexMemoryLights");

const FILE_DEVICE_UNKNOWN: u32 = 0x22;
const FILE_DEVICE_SECURE_OPEN: u32 = 0x100;
const KERNEL_MODE: i8 = 0;
const OBJ_KERNEL_HANDLE: u32 = 0x200;
const WRITE_DAC: u32 = 0x4_0000;
const DACL_SECURITY_INFORMATION: u32 = 4;
const PAGE_READWRITE_NOCACHE: u32 = 0x204;

const IRP_MJ_CREATE: usize = 0;
const IRP_MJ_CLOSE: usize = 2;
const IRP_MJ_DEVICE_CONTROL: usize = 14;
const IRP_MJ_CLEANUP: usize = 18;

/// Lives in the device's own memory, from `DriverEntry` to `unload`.
struct State {
    /// One request at a time: a transfer is several steps on the same registers.
    turn: KMUTANT,
    chip: Chip,
    lights: Lights,
}

/// The controller's ports, and the page with byte 2 of the power management registers.
struct Chip {
    base: u16,
    pm: *mut u8,
}

impl Hardware for Chip {
    fn read(&mut self, reg: Reg) -> u8 {
        // SAFETY: `base` was checked to be the SMBus controller, and `Reg` only has its registers.
        unsafe { inb(self.base + reg as u16) }
    }

    fn write(&mut self, reg: Reg, value: u8) {
        // SAFETY: as in `read`.
        unsafe { outb(self.base + reg as u16, value) }
    }

    fn port(&mut self) -> u8 {
        // SAFETY: `pm` maps 8 bytes until `unload`.
        unsafe { self.pm.add(2).read_volatile() }
    }

    fn set_port(&mut self, value: u8) {
        // SAFETY: as in `port`.
        unsafe { self.pm.add(2).write_volatile(value) }
    }

    fn pause(&mut self, microseconds: u32) {
        let mut left = microseconds;
        while left > 0 {
            // Windows asks for no more than 50 at once.
            let now = left.min(50);
            // SAFETY: can be called anywhere.
            unsafe { KeStallExecutionProcessor(now) };
            left -= now;
        }
    }
}

/// Finds the controller. Only reads, and says no to anything but the expected chip.
fn open_chip() -> Result<Chip, NTSTATUS> {
    let mut id = [0u8; 12];
    // Device 20, function 0, in Windows' slot format.
    // SAFETY: the buffer has the length that is given.
    let n = unsafe { HalGetBusDataByOffset(PCIConfiguration, 0, 20, id.as_mut_ptr().cast(), 0, id.len() as u32) };
    let [v0, v1, d0, d1, _, _, _, _, revision, ..] = id;
    if n != id.len() as u32 || !smbus::supported(u16::from_le_bytes([v0, v1]), u16::from_le_bytes([d0, d1]), revision) {
        return Err(STATUS_NOT_SUPPORTED);
    }
    // SAFETY: on this chip the address holds the power management registers.
    let pm = unsafe { MmMapIoSpaceEx(smbus::PM as i64, 8, PAGE_READWRITE_NOCACHE) }.cast::<u8>();
    if pm.is_null() {
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    // SAFETY: both bytes are inside the 8 that were mapped.
    let (low, high) = unsafe { (pm.read_volatile(), pm.add(1).read_volatile()) };
    match smbus::base(low, high) {
        Some(base) => Ok(Chip { base, pm }),
        None => {
            // SAFETY: mapped above, and not used again.
            unsafe { MmUnmapIoSpace(pm.cast(), 8) };
            Err(STATUS_NOT_SUPPORTED)
        }
    }
}

/// Lets only the system and administrators open the device. `create` checks it a second time.
unsafe fn protect(device: *mut DEVICE_OBJECT) -> NTSTATUS {
    // The bindings would take this function from ntdll.dll, which a driver can't load, so the
    // kernel is asked for its own.
    type SetSecurity = unsafe extern "system" fn(HANDLE, u32, *const c_void) -> NTSTATUS;
    static SET_SECURITY: Name<19> = Name::new("ZwSetSecurityObject");
    let mut handle: HANDLE = null_mut();
    // SAFETY: the type is the function's documented one. `device` was just made. The handle is the
    // kernel's own and closed here.
    unsafe {
        let found = MmGetSystemRoutineAddress(&SET_SECURITY.get());
        if found.is_null() {
            return STATUS_NOT_SUPPORTED;
        }
        let set_security = core::mem::transmute::<*mut c_void, SetSecurity>(found);
        let s = ObOpenObjectByPointer(device.cast(), OBJ_KERNEL_HANDLE, null(), WRITE_DAC, 0, KERNEL_MODE, &mut handle);
        if s < 0 {
            return s;
        }
        let s = set_security(handle, DACL_SECURITY_INFORMATION, ADMINS_ONLY.0.as_ptr().cast());
        ObCloseHandle(handle, KERNEL_MODE);
        s
    }
}

#[unsafe(no_mangle)]
unsafe extern "system" fn DriverEntry(driver: *mut DRIVER_OBJECT, _registry: *const UNICODE_STRING) -> NTSTATUS {
    let chip = match open_chip() {
        Ok(c) => c,
        Err(s) => return s,
    };
    let pm = chip.pm;
    let (name, link) = (DEVICE_NAME.get(), LINK_NAME.get());
    let mut device: *mut DEVICE_OBJECT = null_mut();
    // SAFETY: Windows gives a valid driver object. Until this returns, nobody can open the device,
    // because Windows marks it as still starting.
    unsafe {
        let size = size_of::<State>() as u32;
        let mut s = IoCreateDevice(driver, size, &name, FILE_DEVICE_UNKNOWN, FILE_DEVICE_SECURE_OPEN, true, &mut device);
        if s >= 0 {
            let state = (*device).DeviceExtension.cast::<State>();
            (&raw mut (*state).chip).write(chip);
            (&raw mut (*state).lights).write(Lights::new());
            KeInitializeMutex(&raw mut (*state).turn, 0);

            (*driver).MajorFunction[IRP_MJ_CREATE] = Some(create);
            (*driver).MajorFunction[IRP_MJ_CLEANUP] = Some(close);
            (*driver).MajorFunction[IRP_MJ_CLOSE] = Some(close);
            (*driver).MajorFunction[IRP_MJ_DEVICE_CONTROL] = Some(control);
            (*driver).DriverUnload = Some(unload);

            s = protect(device);
            if s >= 0 {
                s = IoCreateSymbolicLink(&link, &name);
            }
            if s < 0 {
                IoDeleteDevice(device);
            }
        }
        if s < 0 {
            MmUnmapIoSpace(pm.cast(), 8);
        }
        s
    }
}

/// Windows calls this only when nothing has the device open.
unsafe extern "system" fn unload(driver: *const DRIVER_OBJECT) {
    let link = LINK_NAME.get();
    // SAFETY: `DriverEntry` succeeded, so the link, the device and the mapping exist.
    unsafe {
        IoDeleteSymbolicLink(&link);
        let device = (*driver).DeviceObject;
        let state = (*device).DeviceExtension.cast::<State>();
        MmUnmapIoSpace((*state).chip.pm.cast(), 8);
        IoDeleteDevice(device);
    }
}

unsafe fn finish(irp: *mut IRP, status: NTSTATUS, length: usize) -> NTSTATUS {
    // SAFETY: the caller got `irp` from Windows and doesn't use it again.
    unsafe {
        (*irp).IoStatus.Anonymous.Status = status;
        (*irp).IoStatus.Information = length;
        IofCompleteRequest(irp, 0);
    }
    status
}

/// Whether the program that is asking runs as administrator or system, also when it borrows
/// someone's identity.
fn asked_by_admin() -> bool {
    let mut who = SECURITY_SUBJECT_CONTEXT::default();
    // SAFETY: taken, locked, unlocked and released in this order. The primary token always exists.
    unsafe {
        SeCaptureSubjectContext(&mut who);
        SeLockSubjectContext(&who);
        let ok = SeTokenIsAdmin(who.PrimaryToken) && (who.ClientToken.is_null() || SeTokenIsAdmin(who.ClientToken));
        SeUnlockSubjectContext(&who);
        SeReleaseSubjectContext(&mut who);
        ok
    }
}

unsafe extern "system" fn create(_: *const DEVICE_OBJECT, irp: *mut IRP) -> NTSTATUS {
    let status = if asked_by_admin() { STATUS_SUCCESS } else { STATUS_ACCESS_DENIED };
    // SAFETY: Windows gave this request to us.
    unsafe { finish(irp, status, 0) }
}

unsafe extern "system" fn close(_: *const DEVICE_OBJECT, irp: *mut IRP) -> NTSTATUS {
    // SAFETY: Windows gave this request to us.
    unsafe { finish(irp, STATUS_SUCCESS, 0) }
}

unsafe extern "system" fn control(device: *const DEVICE_OBJECT, irp: *mut IRP) -> NTSTATUS {
    // SAFETY: with the buffered method, Windows made `SystemBuffer` as long as the longer of the
    // two lengths and copies the answer out itself. With two zero lengths the buffer is NULL, which
    // becomes an empty slice. `turn` gives this thread the only access to the rest of the state.
    unsafe {
        let stack = (*irp).Tail.Overlay.Anonymous2.Anonymous.CurrentStackLocation;
        let p = (*stack).Parameters.DeviceIoControl;
        let (input, output) = (p.InputBufferLength as usize, p.OutputBufferLength as usize);
        let data = (*irp).AssociatedIrp.SystemBuffer.cast::<u8>();
        let buffer = if data.is_null() { &mut [][..] } else { core::slice::from_raw_parts_mut(data, input.max(output)) };

        let state = (*device).DeviceExtension.cast::<State>();
        let turn = &raw mut (*state).turn;
        let s = KeWaitForSingleObject(turn.cast(), Executive, KERNEL_MODE, false, null());
        if s != STATUS_SUCCESS {
            return finish(irp, STATUS_DEVICE_NOT_READY, 0);
        }
        let result = (*state).lights.handle(&mut (*state).chip, p.IoControlCode, buffer, input, output);
        KeReleaseMutex(turn, false);
        match result {
            Ok(n) => finish(irp, STATUS_SUCCESS, n),
            Err(e) => finish(irp, status(e), 0),
        }
    }
}

fn status(e: Error) -> NTSTATUS {
    match e {
        Error::Invalid => STATUS_INVALID_PARAMETER,
        Error::TooSmall => STATUS_BUFFER_TOO_SMALL,
        Error::Busy => STATUS_DEVICE_NOT_READY,
        Error::NoAnswer => STATUS_NO_SUCH_DEVICE,
        Error::Bus => STATUS_IO_DEVICE_ERROR,
        Error::Timeout => STATUS_IO_TIMEOUT,
    }
}

/// A panic here would stop the whole computer. This names a function that doesn't exist, so the
/// driver only links when the compiler proved that no code in it can panic.
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe extern "C" {
        fn this_driver_contains_code_that_could_panic() -> !;
    }
    // SAFETY: never linked, see above.
    unsafe { this_driver_contains_code_that_could_panic() }
}
