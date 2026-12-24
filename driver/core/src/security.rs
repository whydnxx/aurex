//! Who may open the driver.

/// A security descriptor in Windows' own layout: `D:P(A;;FA;;;SY)(A;;FA;;;BA)`, that is only the
/// system and elevated administrators.
#[repr(C, align(8))]
pub struct Descriptor(pub [u8; 72]);

pub static ADMINS_ONLY: Descriptor = Descriptor([
    // Revision 1, "self-relative, access list present, not inherited", no owner, group or audit list.
    1, 0, 0x04, 0x90, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 20, 0, 0, 0, //
    // An access list of 52 bytes with two entries.
    2, 0, 52, 0, 2, 0, 0, 0, //
    // Allow everything a file allows to S-1-5-18, the system.
    0, 0, 20, 0, 0xFF, 0x01, 0x1F, 0x00, 1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0, //
    // The same to S-1-5-32-544, administrators.
    0, 0, 24, 0, 0xFF, 0x01, 0x1F, 0x00, 1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 0x02, 0, 0,
]);

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::{Authorization::ConvertSecurityDescriptorToStringSecurityDescriptorW, DACL_SECURITY_INFORMATION};

    #[test]
    #[allow(unsafe_code)]
    fn windows_reads_it_as_meant() {
        let mut text = std::ptr::null_mut();
        let mut len = 0;
        let d = ADMINS_ONLY.0.as_ptr() as *mut _;
        // SAFETY: the descriptor is complete, and the text is copied before the test ends.
        let text = unsafe {
            assert_ne!(ConvertSecurityDescriptorToStringSecurityDescriptorW(d, 1, DACL_SECURITY_INFORMATION, &mut text, &mut len), 0);
            String::from_utf16_lossy(std::slice::from_raw_parts(text, len as usize))
        };
        assert_eq!(text.trim_end_matches('\0'), "D:P(A;;FA;;;SY)(A;;FA;;;BA)");
    }
}
