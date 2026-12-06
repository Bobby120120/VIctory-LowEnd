//! The title's internal render scale, pinned at load (`VICTORY_RENDER_SCALE`,
//! `VICTORY_OWN_UPSCALER`; each off without it).
//!
//! From Keel62155/VIctoryUnified `crates/victory-loader/src/hooks.rs`, which
//! took it from vitutu1/victory-perf and ZigZagBoi1/ScarlettPort
//! (GPL-3.0-or-later). Only per-build offsets and short byte signatures live
//! here (asset policy: nothing of the title itself). Every patch checks the
//! build's hash and the exact bytes it replaces, and does nothing otherwise;
//! the files on disk are never changed.
//!
//! Why here: the Series S world is drawn into a 1920x1080 plane through FSR
//! from 2/3 of that (test33's log: FSR 3.1.6 context on the host), and the
//! card was 89-98% busy. `VICTORY_DISPLAY_MODE` does not change the size the
//! title draws at: it matches its own mode table.

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// First 16 hex digits of the BLAKE3 of the 1.0.2.1 executable.
const BUILD_1_0_2_1: &str = "b99f876b74d4a77f";

/// Pins the title's internal render scale (`0.2..=1.0` of the output size).
pub(crate) const RENDER_SCALE_ENV: &str = "VICTORY_RENDER_SCALE";
/// Makes the title use its own temporal upscaler on every console profile
/// (Series S otherwise picks FSR).
pub(crate) const OWN_UPSCALER_ENV: &str = "VICTORY_OWN_UPSCALER";

/// One code patch: `rva` must hold exactly `expect` before `new` is written.
struct Patch {
    what: &'static str,
    rva: usize,
    expect: Vec<u8>,
    new: Vec<u8>,
}

/// The upscaler choice: `mov eax, 6` (own upscaler) then `cmovne eax, ecx`
/// (FSR when the profile asks for it). NOPing the cmovne keeps 6.
fn own_upscaler() -> Patch {
    Patch {
        what: "upscaler: always the title's own",
        rva: 0x7e9426,
        expect: vec![0x0F, 0x45, 0xC1],
        new: vec![0x0F, 0x1F, 0x00],
    }
}

/// Read-only float constants of this build usable as the FSR scale:
/// value, RVA.
const FSR_SCALES: [(f32, usize); 4] = [(0.5, 0x5fc6edc), (0.4, 0x5fc6f90), (1.0 / 3.0, 0x615a240), (0.75, 0x6159b04)];

/// The render-scale patches for `scale`, with the image at `base`:
/// - the own upscaler's minimum scale (an immediate, 2/3 by default) set to
///   `scale` and its maximum made equal to the minimum (`vmaxss` ->
///   `vmovss`), so the scale is fixed;
/// - FSR's scale (a load of 2/3 on Series S) pointed at a constant equal to
///   `scale`, when this build has one; its maximum size is left alone unless
///   `VICTORY_FSR_MAX_PATCH=1` (the fork saw a black picture with it at 0.5).
fn render_scale_patches(base: usize, scale: f32, fsr: bool) -> Vec<Patch> {
    let mut patches = vec![
        Patch {
            what: "render scale: own upscaler minimum",
            rva: 0x28f1e7e,
            expect: vec![0xAB, 0xAA, 0x2A, 0x3F],
            new: scale.to_le_bytes().to_vec(),
        },
        Patch {
            what: "render scale: own upscaler maximum = minimum",
            rva: 0x28f1e87,
            expect: vec![0xC5, 0xFA, 0x5F, 0x86, 0x90, 0, 0, 0],
            new: vec![0xC5, 0xFA, 0x10, 0x86, 0x90, 0, 0, 0],
        },
    ];
    if !fsr {
        return patches;
    }
    let Some(&(_, constant)) = FSR_SCALES.iter().find(|(v, _)| (v - scale).abs() < 1e-3) else {
        tracing::warn!(
            scale,
            "no FSR constant for this scale (0.5, 0.4, 1/3, 0.75); FSR keeps its own (use {OWN_UPSCALER_ENV}=1)"
        );
        return patches;
    };
    // vmovss xmm0, [rip + disp32]; the next instruction is at +8.
    const LOAD: usize = 0x28ef6b2;
    let disp = (constant as i64 - (LOAD as i64 + 8)) as i32;
    let mut new = vec![0xC5, 0xFA, 0x10, 0x05];
    new.extend_from_slice(&disp.to_le_bytes());
    patches.push(Patch {
        what: "render scale: FSR scale",
        rva: LOAD,
        expect: vec![0xC5, 0xFA, 0x10, 0x05, 0xA2, 0xE2, 0x86, 0x03],
        new,
    });
    if std::env::var_os("VICTORY_FSR_MAX_PATCH").is_some_and(|v| v == "1") {
        patches.push(Patch {
            what: "render scale: FSR maximum = scaled size",
            rva: 0x6300ba8,
            expect: ((base + 0x28ef6f0) as u64).to_le_bytes().to_vec(),
            new: ((base + 0x28ef680) as u64).to_le_bytes().to_vec(),
        });
    }
    patches
}

/// The scale `VICTORY_RENDER_SCALE` asks for, if valid.
fn parse_scale(text: &str) -> Option<f32> {
    let v: f32 = text.trim().parse().ok()?;
    (0.2..=1.0).contains(&v).then_some(v)
}

/// Applies the resolution levers asked for in the environment
/// ([`RENDER_SCALE_ENV`], [`OWN_UPSCALER_ENV`]). Returns how many applied.
///
/// # Safety
/// `base` is the mapped image whose original BLAKE3 is `hash`, and no title
/// code is running yet.
pub(crate) unsafe fn resolution_levers(base: usize, hash: &blake3::Hash) -> usize {
    let scale = std::env::var(RENDER_SCALE_ENV).ok();
    let own = std::env::var_os(OWN_UPSCALER_ENV).is_some_and(|v| v != "0");
    if scale.is_none() && !own {
        return 0;
    }
    // Every image the loader maps comes here (the title's DLLs too); only
    // the 1.0.2.1 executable has the patched places.
    if !hash.to_hex().starts_with(BUILD_1_0_2_1) {
        return 0;
    }
    let mut patches = Vec::new();
    if own {
        patches.push(own_upscaler());
    }
    if let Some(text) = scale {
        match parse_scale(&text) {
            // With the own upscaler forced, FSR is left as it is.
            Some(scale) => patches.extend(render_scale_patches(base, scale, !own)),
            None => tracing::warn!(text, "{RENDER_SCALE_ENV} wants a number in 0.2..=1.0"),
        }
    }
    // SAFETY: forwarded from this function's contract.
    patches.iter().filter(|p| unsafe { apply(base, p) }).count()
}

/// # Safety
/// See [`resolution_levers`].
unsafe fn apply(base: usize, p: &Patch) -> bool {
    let at = (base + p.rva) as *mut u8;
    // SAFETY: the offset is inside the mapped .text of this exact build.
    let now = unsafe { std::slice::from_raw_parts(at, p.expect.len()) };
    if now != p.expect.as_slice() || p.new.len() != p.expect.len() {
        tracing::warn!(what = p.what, "hook skipped: the bytes are not the expected ones");
        return false;
    }
    let mut old = 0;
    // SAFETY: changing the protection of those bytes only, restored below.
    if unsafe { VirtualProtect(at as _, p.new.len(), PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        return false;
    }
    // SAFETY: writable now; the bytes are the ones checked above.
    unsafe {
        std::ptr::copy_nonoverlapping(p.new.as_ptr(), at, p.new.len());
        VirtualProtect(at as _, p.new.len(), old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as _, p.new.len());
    }
    tracing::info!(what = p.what, "hook applied");
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_outside_the_floor_are_refused() {
        assert_eq!(parse_scale("0.5"), Some(0.5));
        assert_eq!(parse_scale(" 1 "), Some(1.0));
        assert_eq!(parse_scale("0.1"), None);
        assert_eq!(parse_scale("1.5"), None);
        assert_eq!(parse_scale("half"), None);
    }

    #[test]
    fn half_scale_patches_both_upscalers() {
        let p = render_scale_patches(0x7ff0_0000_0000, 0.5, true);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].new, 0.5f32.to_le_bytes());
        // The FSR load now reads 0.5 at 0x5fc6edc: disp from the next instruction.
        assert_eq!(p[2].new, [0xC5, 0xFA, 0x10, 0x05, 0x22, 0x78, 0x6D, 0x03]);
        assert!(p.iter().all(|p| p.new.len() == p.expect.len()));
    }

    #[test]
    fn odd_scales_patch_only_the_own_upscaler() {
        assert_eq!(render_scale_patches(0, 0.6, true).len(), 2);
        assert_eq!(render_scale_patches(0, 0.5, false).len(), 2);
    }
}
