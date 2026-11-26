//! The title's hang watchdog. A thread of its own wakes every second and
//! writes to address 0 on purpose when one of three checks fails: a thread
//! it watches has not checked in for five minutes, or the main loop's
//! heartbeat has not moved for 30 of its wakes (two forms of that, one per
//! mode of the thread). On this host a load takes minutes and a frame up to
//! seconds, so a thread that is only slow looks hung: the runs of
//! 2026-11-26 were ended that way 36 s into the world (the first check) and
//! 32 minutes in (the heartbeat).

/// A check: its bytes (`None`: any byte) and where in them the conditional
/// jump to the crash starts; the jump becomes two NOPs.
struct Check {
    name: &'static str,
    pattern: &'static [Option<u8>],
    jump: usize,
}

const CHECKS: [Check; 3] = [
    // `mov ecx, <setting hash>`, `call <gate>`, `test al, al`, `je`,
    // `vucomiss xmm8, xmm7`, `jae <crash>`: a watched thread silent too long.
    Check {
        name: "threads",
        pattern: &[
            Some(0xb9),
            Some(0xd6),
            Some(0xe1),
            Some(0xae),
            Some(0x89),
            Some(0xe8),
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
            None,
        ],
        jump: 18,
    },
    // `mov ebx, 30`, `cmp r15, rax`, `jne <beat moved>`, `dec ebp`,
    // `je <crash>`: the heartbeat unchanged for 30 wakes.
    Check {
        name: "heartbeat",
        pattern: &[
            Some(0xbb),
            Some(0x1e),
            Some(0),
            Some(0),
            Some(0),
            Some(0x49),
            Some(0x39),
            Some(0xc7),
            Some(0x75),
            None,
            Some(0xff),
            Some(0xcd),
            Some(0x74),
            None,
        ],
        jump: 12,
    },
    // The same with `mov eax, 30` and `cmp r15, rcx`, in the other mode.
    Check {
        name: "heartbeat (other mode)",
        pattern: &[
            Some(0xb8),
            Some(0x1e),
            Some(0),
            Some(0),
            Some(0),
            Some(0x49),
            Some(0x39),
            Some(0xcf),
            Some(0x75),
            None,
            Some(0xff),
            Some(0xcd),
            Some(0x74),
            None,
        ],
        jump: 12,
    },
];

/// Makes each check's jump to the crash two NOPs, where that check occurs
/// exactly once (other builds, or a second match, leave it as it is).
/// Returns the names of the checks quieted.
pub fn quiet(image: &mut [u8]) -> Vec<&'static str> {
    CHECKS.iter().filter(|check| quiet_one(image, check)).map(|check| check.name).collect()
}

fn quiet_one(image: &mut [u8], check: &Check) -> bool {
    let fixed: Vec<u8> = check.pattern.iter().map_while(|b| *b).collect();
    let fits = |at: usize| {
        image
            .get(at..at + check.pattern.len())
            .is_some_and(|bytes| check.pattern.iter().zip(bytes).all(|(p, b)| p.is_none_or(|p| p == *b)))
    };
    let at = {
        let mut found = memchr::memmem::find_iter(image, &fixed).filter(|&at| fits(at));
        match (found.next(), found.next()) {
            (Some(at), None) => at,
            _ => return false,
        }
    };
    let jump = at + check.jump;
    image[jump..jump + 2].copy_from_slice(&[0x90, 0x90]);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A check as its pattern describes it, from our own bytes.
    fn bytes(check: &Check) -> Vec<u8> {
        check.pattern.iter().map(|b| b.unwrap_or(0x11)).collect()
    }

    #[test]
    fn quiets_each_check_found_once() {
        let mut image = vec![0u8; 64];
        let mut jumps = Vec::new();
        for check in &CHECKS {
            jumps.push(image.len() + check.jump);
            image.extend(bytes(check));
            image.extend([0u8; 8]);
        }
        let before = image.clone();
        assert_eq!(quiet(&mut image), ["threads", "heartbeat", "heartbeat (other mode)"]);
        for &j in &jumps {
            assert_eq!(image[j..j + 2], [0x90, 0x90]);
        }
        // Nothing else changed.
        let changed: Vec<usize> = (0..image.len()).filter(|&i| image[i] != before[i]).collect();
        assert_eq!(changed.len(), 2 * CHECKS.len());
    }

    #[test]
    fn leaves_a_check_without_exactly_one_match() {
        let mut none = vec![0u8; 64];
        assert!(quiet(&mut none).is_empty());
        let mut two = bytes(&CHECKS[1]);
        two.extend(bytes(&CHECKS[1]));
        let before = two.clone();
        assert!(quiet(&mut two).is_empty());
        assert_eq!(two, before);
        // A check cut off at the very end is not one.
        let mut cut = bytes(&CHECKS[0]);
        cut.pop();
        assert!(quiet(&mut cut).is_empty());
    }
}
