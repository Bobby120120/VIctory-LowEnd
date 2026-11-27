//! Sony DualShock 4 controllers, read as HID devices. Windows gives them no
//! XInput slot, where the title's gamepads come from (`gameinput`): a
//! thread finds the first one connected (USB, or paired over Bluetooth),
//! keeps its latest report, and `gameinput` shows it as the first gamepad
//! while no XInput pad is there. A second thread writes its output report:
//! the title's rumble and the light bar's colour (`VICTORY_DS4_LIGHT`:
//! `RRGGBB`, or `off`; red while the battery is nearly empty). The PS button,
//! which the title is not given, turns red-and-blue police lights on and off.
//! shortcut: one controller.

use std::sync::{Condvar, Mutex, MutexGuard, Once, OnceLock};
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
    /// The battery: its level 0 to 10 (11 full on the cable) in the low
    /// four bits, bit 4 set on the cable; [`BATTERY_UNKNOWN`] in the short
    /// reports Bluetooth sends first.
    pub battery: u8,
}

pub(crate) const BATTERY_UNKNOWN: u8 = 0xff;

/// Whether the battery is nearly empty: off the cable, at 10% or less.
pub(crate) fn low_battery(battery: u8) -> bool {
    battery != BATTERY_UNKNOWN && battery & 0x10 == 0 && battery & 0x0f <= 1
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
        battery: report.get(base + 29).copied().unwrap_or(BATTERY_UNKNOWN),
    })
}

/// What the controller is told: its motors (heavy: the low-frequency left
/// one; light: the right one) and its light bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Output {
    pub heavy: u8,
    pub light: u8,
    pub rgb: [u8; 3],
}

/// The output report for a controller whose reports are `len` bytes: 32 on
/// USB (and the wireless adapter), 0x05; more over Bluetooth, 0x11 with a
/// CRC-32 of 0xA2 and its first 74 bytes in bytes 74 to 77.
pub(crate) fn output_report(out: Output, len: usize) -> Vec<u8> {
    let mut r = vec![0u8; len];
    // Bit 0 the motors, bit 1 the light bar, bit 2 its flashing (none).
    let at = if len < BT_OUTPUT {
        r[0] = 0x05;
        r[1] = 0x07;
        4
    } else {
        r[0] = 0x11;
        r[1] = 0xc0; // a HID report with a CRC
        r[3] = 0x07;
        6
    };
    r[at..at + 5].copy_from_slice(&[out.light, out.heavy, out.rgb[0], out.rgb[1], out.rgb[2]]);
    if len >= BT_OUTPUT {
        let crc = crc32(&[&[0xa2], &r[..BT_OUTPUT - 4]]);
        r[BT_OUTPUT - 4..BT_OUTPUT].copy_from_slice(&crc.to_le_bytes());
    }
    r
}

/// Bluetooth output report 0x11's length (Windows may give a longer one:
/// the rest stays zero).
const BT_OUTPUT: usize = 78;
/// USB output report 0x05's length.
const USB_OUTPUT: usize = 32;

/// CRC-32 (IEEE, as zlib) of the parts one after another.
fn crc32(parts: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for &byte in parts.iter().flat_map(|p| p.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// The light bar's colour: `VICTORY_DS4_LIGHT` (`RRGGBB`, `off`), green
/// by default.
fn light_bar() -> [u8; 3] {
    static COLOUR: OnceLock<[u8; 3]> = OnceLock::new();
    *COLOUR.get_or_init(|| {
        let wanted = std::env::var("VICTORY_DS4_LIGHT").unwrap_or_default();
        parse_colour(&wanted).unwrap_or([0, 255, 40])
    })
}

fn parse_colour(text: &str) -> Option<[u8; 3]> {
    let text = text.trim().trim_start_matches('#');
    if text.eq_ignore_ascii_case("off") {
        return Some([0, 0, 0]);
    }
    let value = (text.len() == 6).then(|| u32::from_str_radix(text, 16).ok()).flatten()?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

static LATEST: Mutex<Option<Report>> = Mutex::new(None);

/// What the writing thread sends, and to which controller.
struct Link {
    /// The title's motors: heavy, light.
    motors: [u8; 2],
    low_battery: bool,
    /// The connected controller's device path (with its NUL) and output
    /// report length.
    device: Option<(Vec<u16>, usize)>,
    /// Counts connections: a new one is sent everything again.
    connection: u64,
}

static LINK: Mutex<Link> = Mutex::new(Link { motors: [0, 0], low_battery: false, device: None, connection: 0 });

/// Police lights on the light bar: red and blue in turn. The PS button
/// (which the title is not given) turns them on and off.
static POLICE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How long each colour of the police lights shows.
const POLICE_STEP: Duration = Duration::from_millis(180);

/// The light bar's colour now: police lights by the clock, else red when the
/// battery is low, else the chosen colour.
fn light_now(low_battery: bool, police: bool, since: std::time::Instant) -> [u8; 3] {
    if police {
        let step = (since.elapsed().as_millis() / POLICE_STEP.as_millis()) % 2;
        return if step == 0 { [255, 0, 0] } else { [0, 40, 255] };
    }
    if low_battery { [255, 0, 0] } else { light_bar() }
}
static CHANGED: Condvar = Condvar::new();

fn link() -> MutexGuard<'static, Link> {
    LINK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The latest report of a connected controller, `None` without one. The
/// first call starts the threads that look for one, read it and write it.
pub(crate) fn latest() -> Option<Report> {
    start();
    *LATEST.lock().unwrap_or_else(|e| e.into_inner())
}

fn start() {
    static START: Once = Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("victory-dualshock".into())
            .spawn(read_forever);
        let _ = std::thread::Builder::new()
            .name("victory-dualshock-out".into())
            .spawn(write_forever);
    });
}

/// The title's rumble for the first pad, XInput's motor speeds: low the
/// heavy motor, high the light one.
pub(crate) fn rumble(low: u16, high: u16) {
    start();
    let motors = [(low >> 8) as u8, (high >> 8) as u8];
    let mut link = link();
    if link.motors != motors {
        link.motors = motors;
        CHANGED.notify_all();
    }
}

/// Sony's USB vendor id, and the DualShock 4 (both models) and its
/// wireless adapter.
const SONY: u16 = 0x054c;
const PRODUCTS: [u16; 3] = [0x05c4, 0x09cc, 0x0ba0];

fn read_forever() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Storage::FileSystem::ReadFile;
    loop {
        let Some((handle, path, out_len)) = open() else {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        tracing::info!(
            out_len,
            "a DualShock 4 controller is read as the first gamepad when no XInput pad is there"
        );
        {
            let mut link = link();
            link.device = Some((path, out_len));
            link.connection += 1;
            CHANGED.notify_all();
        }
        let mut buf = [0u8; 1024];
        let mut battery = BATTERY_UNKNOWN;
        let mut ps_down = false;
        loop {
            let mut read = 0;
            // SAFETY: our handle and buffer; a blocking read of one report.
            let ok = unsafe { ReadFile(handle, buf.as_mut_ptr(), buf.len() as u32, &mut read, std::ptr::null_mut()) };
            if ok == 0 {
                break;
            }
            if let Some(report) = parse(&buf[..read as usize]) {
                *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(report);
                let ps = report.buttons & PS != 0;
                if ps && !ps_down {
                    let on = !POLICE.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
                    tracing::info!(on, "DualShock 4 police lights (PS button)");
                    let _link = link();
                    CHANGED.notify_all();
                }
                ps_down = ps;
                if report.battery != battery && report.battery != BATTERY_UNKNOWN {
                    if battery == BATTERY_UNKNOWN || low_battery(report.battery) != low_battery(battery) {
                        tracing::info!(
                            level = report.battery & 0x0f,
                            cable = report.battery & 0x10 != 0,
                            "DualShock 4 battery (0 to 10, 11 full on the cable)"
                        );
                    }
                    battery = report.battery;
                    let low = low_battery(battery);
                    let mut link = link();
                    if link.low_battery != low {
                        link.low_battery = low;
                        CHANGED.notify_all();
                    }
                }
            }
        }
        *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = None;
        {
            let mut link = link();
            link.device = None;
            link.connection += 1;
            CHANGED.notify_all();
        }
        // SAFETY: the handle `open` gave us.
        unsafe { CloseHandle(handle) };
        tracing::info!("the DualShock 4 controller is gone");
    }
}

/// A handle of the writing thread's own (a write behind the blocking read
/// on the reader's handle would wait for the next report).
struct Port(windows_sys::Win32::Foundation::HANDLE);

impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: the handle `CreateFileW` gave us.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// A writing handle of the controller at `path` (NUL-terminated).
fn open_for_writing(path: &[u16]) -> Option<Port> {
    use windows_sys::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    // SAFETY: a NUL-terminated device path of SetupAPI's.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    (handle != INVALID_HANDLE_VALUE).then_some(Port(handle))
}

/// Turns the light bar off and stops the motors of a connected DualShock 4
/// (`victory ds4-off`, which the launcher runs when the game has ended, by
/// any way: the controller keeps its last colour otherwise). Whether one was
/// told.
pub fn light_off() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    let Some((read, path, len)) = open() else {
        return false;
    };
    // SAFETY: the handle `open` gave us.
    unsafe { CloseHandle(read) };
    if len < USB_OUTPUT {
        return false;
    }
    let Some(port) = open_for_writing(&path) else {
        return false;
    };
    let report = output_report(Output { heavy: 0, light: 0, rgb: [0, 0, 0] }, len);
    let mut written = 0;
    // SAFETY: our handle and a buffer of the report's length.
    unsafe { WriteFile(port.0, report.as_ptr(), report.len() as u32, &mut written, std::ptr::null_mut()) != 0 }
}

/// Sends the controller its output report whenever the motors, the battery
/// state or the controller change.
fn write_forever() {
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    // The port, its report length and connection, and what was sent on it.
    let mut port: Option<(Port, usize, u64)> = None;
    let mut sent: Option<Output> = None;
    let mut seen_connection = 0;
    let started = std::time::Instant::now();
    let mut link = link();
    loop {
        if seen_connection != link.connection {
            seen_connection = link.connection;
            port = None;
            sent = None;
            if let Some((path, len)) = link.device.as_ref().filter(|(_, len)| *len >= USB_OUTPUT) {
                match open_for_writing(path) {
                    Some(p) => port = Some((p, *len, seen_connection)),
                    None => tracing::warn!("the DualShock 4 controller could not be opened for its rumble and light bar"),
                }
            }
        }
        let police = POLICE.load(std::sync::atomic::Ordering::Relaxed);
        let out = Output {
            heavy: link.motors[0],
            light: link.motors[1],
            rgb: light_now(link.low_battery, police, started),
        };
        if let Some((handle, len, _)) = port.as_ref().map(|(p, len, c)| (p.0, *len, *c)).filter(|_| sent != Some(out)) {
            drop(link);
            let report = output_report(out, len);
            let mut written = 0;
            // SAFETY: our handle and a buffer of the report's length.
            let ok = unsafe { WriteFile(handle, report.as_ptr(), report.len() as u32, &mut written, std::ptr::null_mut()) };
            if ok == 0 {
                tracing::warn!("a DualShock 4 output report was refused; tried again at the next change");
                port = None;
            } else {
                sent = Some(out);
            }
            link = self::link();
            continue;
        }
        // The police lights change colour by the clock: wake for the next one.
        link = if police {
            CHANGED.wait_timeout(link, POLICE_STEP / 2).unwrap_or_else(|e| e.into_inner()).0
        } else {
            CHANGED.wait(link).unwrap_or_else(|e| e.into_inner())
        };
    }
}

/// The first connected DualShock 4, opened for reading, with its device
/// path (NUL-terminated) and output report length (0: none).
fn open() -> Option<(windows_sys::Win32::Foundation::HANDLE, Vec<u16>, usize)> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid,
        HidD_GetPreparsedData, HidP_GetCaps,
    };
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
                let mut out_len = 0;
                let mut data = 0;
                if HidD_GetPreparsedData(handle, &mut data) {
                    let mut caps: HIDP_CAPS = std::mem::zeroed();
                    if HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS {
                        out_len = usize::from(caps.OutputReportByteLength);
                    }
                    HidD_FreePreparsedData(data);
                }
                let mut wide = Vec::new();
                for i in 0.. {
                    let unit = *path.add(i);
                    wide.push(unit);
                    if unit == 0 {
                        break;
                    }
                }
                found = Some((handle, wide, out_len));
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
    fn battery_is_read_and_low_only_off_the_cable() {
        let mut report = [0u8; 64];
        report[0] = 0x01;
        report[30] = 0x01; // 10%, no cable
        assert_eq!(parse(&report).unwrap().battery, 0x01);
        assert!(low_battery(0x01));
        assert!(!low_battery(0x11), "on the cable");
        assert!(!low_battery(0x08));
        assert!(!low_battery(BATTERY_UNKNOWN));
        // Bluetooth's first, short reports say nothing of it.
        assert_eq!(parse(&[0x01, 128, 128, 128, 128, 8, 0, 0, 0, 0]).unwrap().battery, BATTERY_UNKNOWN);
    }

    #[test]
    fn crc32_is_zlibs() {
        assert_eq!(crc32(&[b"123456789"]), 0xcbf4_3926);
        assert_eq!(crc32(&[b"1234", b"56789"]), 0xcbf4_3926);
    }

    #[test]
    fn output_reports_carry_motors_and_light_bar() {
        let out = Output { heavy: 200, light: 100, rgb: [1, 2, 3] };
        let usb = output_report(out, 32);
        assert_eq!(usb.len(), 32);
        assert_eq!(&usb[..9], &[0x05, 0x07, 0, 0, 100, 200, 1, 2, 3]);
        // Bluetooth: Windows' report length may be longer than the 78 bytes.
        let bt = output_report(out, 547);
        assert_eq!(bt.len(), 547);
        assert_eq!(&bt[..11], &[0x11, 0xc0, 0, 0x07, 0, 0, 100, 200, 1, 2, 3]);
        let crc = crc32(&[&[0xa2], &bt[..74]]);
        assert_eq!(bt[74..78], crc.to_le_bytes());
        assert!(bt[78..].iter().all(|&b| b == 0));
    }

    #[test]
    fn police_lights_take_turns_and_win_over_the_rest() {
        let now = std::time::Instant::now();
        assert_eq!(light_now(false, true, now), [255, 0, 0]);
        let later = now - POLICE_STEP;
        assert_eq!(light_now(true, true, later), [0, 40, 255], "blue after one step, even on a low battery");
        assert_eq!(light_now(true, false, now), [255, 0, 0], "low battery: red");
    }

    #[test]
    fn light_bar_colours_parse() {
        assert_eq!(parse_colour("ff2a8a"), Some([0xff, 0x2a, 0x8a]));
        assert_eq!(parse_colour("#00FF00"), Some([0, 255, 0]));
        assert_eq!(parse_colour("off"), Some([0, 0, 0]));
        assert_eq!(parse_colour(""), None);
        assert_eq!(parse_colour("12345"), None);
        assert_eq!(parse_colour("zzzzzz"), None);
    }

    #[test]
    fn other_reports_are_not_pads() {
        assert_eq!(parse(&[0x05, 0, 0]), None);
        assert_eq!(parse(&[0x01, 1, 2]), None);
        assert_eq!(parse(&[]), None);
    }
}
