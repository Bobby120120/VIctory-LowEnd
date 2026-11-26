//! Sony DualShock 4 controllers, read as HID devices. Windows gives them no
//! XInput slot, where the title's gamepads come from (`gameinput`): a
//! thread finds the first one connected (USB, or paired over Bluetooth),
//! keeps its latest report, and `gameinput` shows it as the first gamepad
//! while no XInput pad is there.
//! shortcut: no rumble or light bar (output reports), one controller.

use std::sync::{Mutex, Once};
use std::time::Duration;

/// What the controller's last report said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Report {
    /// Left x, left y, right x, right y: 0 to 255, 128 the centre, y down.
    pub sticks: [u8; 4],
    /// L2 and R2, 0 to 255.
    pub triggers: [u8; 2],
    /// The d-pad: 0 up, clockwise to 7 (up-left); 8 or more: none.
    pub hat: u8,
    /// [`SQUARE`] and the rest.
    pub buttons: u16,
}

pub(crate) const SQUARE: u16 = 1;
pub(crate) const CROSS: u16 = 1 << 1;
pub(crate) const CIRCLE: u16 = 1 << 2;
pub(crate) const TRIANGLE: u16 = 1 << 3;
pub(crate) const L1: u16 = 1 << 4;
pub(crate) const R1: u16 = 1 << 5;
pub(crate) const SHARE: u16 = 1 << 6;
pub(crate) const OPTIONS: u16 = 1 << 7;
pub(crate) const L3: u16 = 1 << 8;
pub(crate) const R3: u16 = 1 << 9;
pub(crate) const PS: u16 = 1 << 10;
pub(crate) const TOUCHPAD: u16 = 1 << 11;

/// Parses an input report: 0x01 (USB, and Bluetooth until the controller is
/// asked for its full reports) or 0x11 (Bluetooth, two bytes more ahead).
pub(crate) fn parse(report: &[u8]) -> Option<Report> {
    let base = match report.first()? {
        0x01 => 1,
        0x11 => 3,
        _ => return None,
    };
    let r = report.get(base..base + 9)?;
    let bits: [(u16, bool); 12] = [
        (SQUARE, r[4] & 0x10 != 0),
        (CROSS, r[4] & 0x20 != 0),
        (CIRCLE, r[4] & 0x40 != 0),
        (TRIANGLE, r[4] & 0x80 != 0),
        (L1, r[5] & 0x01 != 0),
        (R1, r[5] & 0x02 != 0),
        (SHARE, r[5] & 0x10 != 0),
        (OPTIONS, r[5] & 0x20 != 0),
        (L3, r[5] & 0x40 != 0),
        (R3, r[5] & 0x80 != 0),
        (PS, r[6] & 0x01 != 0),
        (TOUCHPAD, r[6] & 0x02 != 0),
    ];
    Some(Report {
        sticks: [r[0], r[1], r[2], r[3]],
        triggers: [r[7], r[8]],
        hat: r[4] & 0x0f,
        buttons: bits.iter().filter(|(_, on)| *on).fold(0, |all, (bit, _)| all | bit),
    })
}

static LATEST: Mutex<Option<Report>> = Mutex::new(None);

/// The latest report of a connected controller, `None` without one. The
/// first call starts the thread that looks for one and reads it.
pub(crate) fn latest() -> Option<Report> {
    static START: Once = Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("victory-dualshock".into())
            .spawn(read_forever);
    });
    *LATEST.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sony's USB vendor id, and the DualShock 4 (both models) and its
/// wireless adapter.
const SONY: u16 = 0x054c;
const PRODUCTS: [u16; 3] = [0x05c4, 0x09cc, 0x0ba0];

fn read_forever() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Storage::FileSystem::ReadFile;
    loop {
        let Some(handle) = open() else {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        tracing::info!("a DualShock 4 controller is read as the first gamepad when no XInput pad is there");
        let mut buf = [0u8; 1024];
        loop {
            let mut read = 0;
            // SAFETY: our handle and buffer; a blocking read of one report.
            let ok = unsafe { ReadFile(handle, buf.as_mut_ptr(), buf.len() as u32, &mut read, std::ptr::null_mut()) };
            if ok == 0 {
                break;
            }
            if let Some(report) = parse(&buf[..read as usize]) {
                *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(report);
            }
        }
        *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // SAFETY: the handle `open` gave us.
        unsafe { CloseHandle(handle) };
        tracing::info!("the DualShock 4 controller is gone");
    }
}

/// The first connected DualShock 4, opened for reading.
fn open() -> Option<windows_sys::Win32::Foundation::HANDLE> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{HIDD_ATTRIBUTES, HidD_GetAttributes, HidD_GetHidGuid};
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    // SAFETY: plain SetupAPI and HID queries on structures of their sizes;
    // every handle opened is closed or returned.
    unsafe {
        let mut hid = std::mem::zeroed();
        HidD_GetHidGuid(&mut hid);
        let set = SetupDiGetClassDevsW(&hid, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == INVALID_HANDLE_VALUE as isize {
            return None;
        }
        let mut found = None;
        for index in 0.. {
            let mut interface: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            interface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &hid, index, &mut interface) == 0 {
                break;
            }
            let mut needed = 0;
            SetupDiGetDeviceInterfaceDetailW(set, &interface, std::ptr::null_mut(), 0, &mut needed, std::ptr::null_mut());
            // Words, for the structure's alignment.
            let mut room = vec![0u64; (needed as usize).div_ceil(8).max(1)];
            let detail = room.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &interface, detail, needed, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                continue;
            }
            let path = (&raw const (*detail).DevicePath).cast::<u16>();
            let handle = CreateFileW(
                path,
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                continue;
            }
            let mut attributes: HIDD_ATTRIBUTES = std::mem::zeroed();
            attributes.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
            if HidD_GetAttributes(handle, &mut attributes)
                && attributes.VendorID == SONY
                && PRODUCTS.contains(&attributes.ProductID)
            {
                found = Some(handle);
                break;
            }
            CloseHandle(handle);
        }
        SetupDiDestroyDeviceInfoList(set);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A USB report: left stick full left and up, Cross and L1 held, the
    /// d-pad right, R2 half pressed.
    #[test]
    fn usb_reports_parse() {
        let mut report = [0u8; 64];
        report[0] = 0x01;
        report[1..5].copy_from_slice(&[0, 0, 128, 128]);
        report[5] = 0x20 | 2; // Cross, d-pad right
        report[6] = 0x01; // L1
        report[8] = 0; // L2
        report[9] = 128; // R2
        let r = parse(&report).unwrap();
        assert_eq!(r.sticks, [0, 0, 128, 128]);
        assert_eq!(r.hat, 2);
        assert_eq!(r.buttons, CROSS | L1);
        assert_eq!(r.triggers, [0, 128]);
    }

    /// A Bluetooth report has two bytes more before the same layout.
    #[test]
    fn bluetooth_reports_parse_two_bytes_on() {
        let mut report = [0u8; 78];
        report[0] = 0x11;
        report[3..7].copy_from_slice(&[255, 128, 128, 255]);
        report[7] = 0x80 | 8; // Triangle, no d-pad
        report[8] = 0x20; // Options
        report[9] = 0x02; // touchpad click
        let r = parse(&report).unwrap();
        assert_eq!(r.sticks, [255, 128, 128, 255]);
        assert_eq!(r.hat, 8);
        assert_eq!(r.buttons, TRIANGLE | OPTIONS | TOUCHPAD);
    }

    #[test]
    fn other_reports_are_not_pads() {
        assert_eq!(parse(&[0x05, 0, 0]), None);
        assert_eq!(parse(&[0x01, 1, 2]), None);
        assert_eq!(parse(&[]), None);
    }
}
