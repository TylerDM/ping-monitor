//! Whether this copy runs from an MSIX package (the Microsoft Store build)
//! or was installed by the MSI.
//!
//! The same exe goes into both. Packaged, the Store installs updates and the
//! Windows App Runtime, and starting at sign-in is the package's startup task
//! instead of a `Run` entry.

use std::sync::OnceLock;
use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

pub fn is_packaged() -> bool {
    static PACKAGED: OnceLock<bool> = OnceLock::new();
    *PACKAGED.get_or_init(|| {
        let mut length = 0u32;
        // Fails with APPMODEL_ERROR_NO_PACKAGE when there is no package, and
        // asks for a bigger buffer when there is one.
        let status = unsafe { GetCurrentPackageFullName(&mut length, None) };
        status == ERROR_INSUFFICIENT_BUFFER
    })
}
