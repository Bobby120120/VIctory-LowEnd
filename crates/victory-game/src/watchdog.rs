//! The title's hang watchdog. A thread of its own wakes every second and, if
//! one of the threads it watches has not checked in for five minutes,
//! writes to address 0 on purpose. On this host a load takes ten minutes
//! and a frame up to seconds, so a thread that is only slow looks hung: the
//! run of 2026-11-26 was ended that way 36 s after entering the world.

/// Locates the watchdog's check: `mov ecx, <setting hash>`, `call <gate>`,
/// then (`None`: any byte) `test al, al`, `je`, `vucomiss xmm8, xmm7`, and
/// last the `jae` to the deliberate crash.
const PREFIX: [u8; 6] = [0xb9, 0xd6, 0xe1, 0xae, 0x89, 0xe8];
const REST: [Option<u8>; 13] = [
    None,
    None,
    None,
    None,
    Some(0x84),
    Some(0xc0),
    Some(0x74),
    None,
    Some(0xc5),
    Some(0x78),
    Some(0x2e),
    Some(0xc7),
    Some(0x73),
];

/// Makes the check's `jae` two NOPs, so the watchdog never crashes the title.
/// Only when the pattern occurs exactly once (other builds, or a second
/// match, leave the image as it is). Returns whether it patched.
pub fn quiet(image: &mut [u8]) -> bool {
    let fits = |at: usize| {
        image
            .get(at + PREFIX.len()..at + PREFIX.len() + REST.len() + 1)
            .is_some_and(|rest| REST.iter().zip(rest).all(|(p, b)| p.is_none_or(|p| p == *b)))
    };
    let at = {
        let mut found = memchr::memmem::find_iter(image, &PREFIX).filter(|&at| fits(at));
        match (found.next(), found.next()) {
            (Some(at), None) => at,
            _ => return false,
        }
    };
    let jae = at + PREFIX.len() + REST.len() - 1;
    image[jae..jae + 2].copy_from_slice(&[0x90, 0x90]);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A check as the pattern describes it, from our own bytes.
    fn check() -> Vec<u8> {
        let mut c = PREFIX.to_vec();
        c.extend(REST.iter().map(|b| b.unwrap_or(0x11)));
        c.push(0x2e); // the jae's distance
        c
    }

    #[test]
    fn quiets_a_single_check() {
        let mut image = vec![0u8; 64];
        image.extend(check());
        image.extend([0u8; 8]);
        let jae = 64 + PREFIX.len() + REST.len() - 1;
        assert!(quiet(&mut image));
        assert_eq!(image[jae..jae + 2], [0x90, 0x90]);
        assert_eq!(image[jae - 1], 0xc7);
    }

    #[test]
    fn leaves_images_without_exactly_one() {
        let mut none = vec![0u8; 64];
        assert!(!quiet(&mut none));
        let mut two = check();
        two.extend(check());
        let before = two.clone();
        assert!(!quiet(&mut two));
        assert_eq!(two, before);
        // A cut-off check at the very end is not one.
        let mut cut = check();
        cut.pop();
        assert!(!quiet(&mut cut));
    }
}
