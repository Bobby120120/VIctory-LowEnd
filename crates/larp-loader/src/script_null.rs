//! Lets the title's script interpreter go on past a null pointer.
//!
//! The chapter 1 console game at the safehouse TV dies in the interpreter's
//! LOAD (`mov edx, [rdx]`, retail `b99f876b` `+0x3de5030`, read of 0x2c): the
//! mission's script reads a field of a structure it was given no address
//! for. It depends on timing: the same build and save pass now and then
//! (larpcity/larp#1535, #2898). What leaves the address null is not known.
//! Here such a read gives 0 and such a write does nothing, in the
//! interpreter only, and each is reported with the script's position.
//!
//! shortcut: a script that loops without yielding until the value is not 0 hangs
//! instead of crashing; replace this once the source of the null is known.

use crate::crash::locate;
use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, EXCEPTION_RECORD, ReadProcessMemory, RtlLookupFunctionEntry,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Windows maps nothing below this: an address here is a null pointer plus an offset.
const NULL_END: usize = 0x1_0000;

/// The interpreter's first bytes, its size, and its LOAD (pop the address,
/// read it) at its offset. Another build's fails one of them, and nothing is done there.
const HEAD: [u8; 32] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xd8,
    0x04, 0x00, 0x00, 0xc5, 0xf9, 0x7f, 0xb4, 0x24, 0xc0, 0x04, 0x00, 0x00, 0x80, 0x79, 0x10, 0x01,
];
const SIZE: u32 = 0x765b;
const LOAD_AT: usize = 0x2ad8;
const LOAD: [u8; 10] = [0x49, 0x8b, 0x4d, 0x00, 0x48, 0x8b, 0x51, 0xf8, 0x8b, 0x12];

/// What going on past an instruction takes: its length, and the general
/// register it would have loaded with the bits it would have written.
#[derive(Debug, PartialEq)]
struct Skip {
    len: u64,
    clear: Option<(usize, u64)>,
}

/// The skip for a plain move between a general register (or a constant) and
/// memory, or `None` for any other instruction.
fn skip(code: &[u8]) -> Option<Skip> {
    let ins = Decoder::new(64, code, DecoderOptions::NONE).decode();
    if ins.is_invalid()
        || !matches!(
            ins.mnemonic(),
            Mnemonic::Mov | Mnemonic::Movzx | Mnemonic::Movsx | Mnemonic::Movsxd
        )
    {
        return None;
    }
    let len = ins.len() as u64;
    if ins.op0_kind() == OpKind::Memory {
        return Some(Skip { len, clear: None });
    }
    let to = ins.op0_register();
    if ins.op1_kind() != OpKind::Memory
        || !to.is_gpr()
        || matches!(
            to,
            Register::AH | Register::CH | Register::DH | Register::BH
        )
    {
        return None;
    }
    // A 32-bit write clears the upper half as well; an 8 or 16-bit one keeps the rest.
    let bits = match to.size() {
        1 => 0xff,
        2 => 0xffff,
        _ => u64::MAX,
    };
    Some(Skip {
        len,
        clear: Some((to.full_register().number(), bits)),
    })
}

/// Copies `N` bytes at `at`, or `None` where they cannot be read.
fn read<const N: usize>(at: usize) -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    let mut got = 0;
    // SAFETY: the system checks the source; the destination is `N` bytes of ours.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            at as *const _,
            bytes.as_mut_ptr().cast(),
            N,
            &mut got,
        )
    };
    (ok != 0 && got == N).then_some(bytes)
}

/// Whether `rip` is in the title's script interpreter.
fn in_interpreter(rip: u64) -> bool {
    let mut image = 0;
    // SAFETY: looks up the function table entry covering `rip`, if any.
    let entry = unsafe { RtlLookupFunctionEntry(rip, &mut image, std::ptr::null_mut()) };
    if entry.is_null() {
        return false;
    }
    // SAFETY: the entry the system just found.
    let (begin, end) = unsafe { ((*entry).BeginAddress, (*entry).EndAddress) };
    let at = image as usize + begin as usize;
    end.wrapping_sub(begin) == SIZE && read(at) == Some(HEAD) && read(at + LOAD_AT) == Some(LOAD)
}

/// Takes a null access of the script interpreter: true when the thread can go on.
pub(crate) fn take(record: &EXCEPTION_RECORD, context: &mut CONTEXT) -> bool {
    static TAKEN: AtomicU32 = AtomicU32::new(0);
    let [kind, at, ..] = record.ExceptionInformation;
    if record.ExceptionCode != EXCEPTION_ACCESS_VIOLATION
        || kind > 1
        || at >= NULL_END
        || !in_interpreter(context.Rip)
    {
        return false;
    }
    let Some(skip) = read::<15>(context.Rip as usize).and_then(|code| skip(&code)) else {
        return false;
    };
    let n = TAKEN.fetch_add(1, Ordering::Relaxed) + 1;
    // The first ones whole, then ever fewer: a script may do it every frame.
    if n <= 16 || n.is_power_of_two() {
        let hex = |b: &[u8]| {
            b.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        // `rsi`: past the script's operation; `r13`: where its stack's top is kept.
        let script = read::<48>((context.Rsi as usize).wrapping_sub(48)).map(|b| hex(&b));
        let stack = read::<8>(context.R13 as usize)
            .and_then(|top| read::<64>(usize::from_le_bytes(top).wrapping_sub(64)))
            .map(|b| {
                b.chunks(8)
                    .map(|w| {
                        format!(
                            "{:#x}",
                            w.iter().rev().fold(0u64, |v, b| v << 8 | u64::from(*b))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            });
        eprintln!(
            "larp: a script of the title's {} through a null pointer ({at:#x}) at {}, {} and the script goes on (number {n}); \
             the script up to here: {}; its stack's top: {}",
            if kind == 0 { "read" } else { "wrote" },
            locate(context.Rip as usize),
            if kind == 0 {
                "it gets 0"
            } else {
                "nothing is written"
            },
            script.as_deref().unwrap_or("not readable"),
            stack.as_deref().unwrap_or("not readable"),
        );
    }
    if let Some((register, bits)) = skip.clear {
        *crate::crash::gpr(context, register as u8) &= !bits;
    }
    context.Rip += skip.len;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_load_gives_zero_and_a_store_is_dropped() {
        // mov edx, [rdx], the LOAD of the report: the whole of rdx
        assert_eq!(
            skip(&[0x8b, 0x12]),
            Some(Skip {
                len: 2,
                clear: Some((2, u64::MAX))
            })
        );
        // mov r9d, [rax+10h]; mov rax, [rax]
        assert_eq!(
            skip(&[0x44, 0x8b, 0x48, 0x10]),
            Some(Skip {
                len: 4,
                clear: Some((9, u64::MAX))
            })
        );
        assert_eq!(
            skip(&[0x48, 0x8b, 0x00]),
            Some(Skip {
                len: 3,
                clear: Some((0, u64::MAX))
            })
        );
        // mov cl, [rax]; movzx eax, word ptr [rax+rcx]
        assert_eq!(
            skip(&[0x8a, 0x08]),
            Some(Skip {
                len: 2,
                clear: Some((1, 0xff))
            })
        );
        assert_eq!(
            skip(&[0x0f, 0xb7, 0x04, 0x08]),
            Some(Skip {
                len: 4,
                clear: Some((0, u64::MAX))
            })
        );
        // mov [rcx], eax; mov [rax+rdx], cl
        assert_eq!(
            skip(&[0x89, 0x01]),
            Some(Skip {
                len: 2,
                clear: None
            })
        );
        assert_eq!(
            skip(&[0x88, 0x0c, 0x10]),
            Some(Skip {
                len: 3,
                clear: None
            })
        );
    }

    #[test]
    fn anything_else_is_left_to_crash() {
        // mov ah, [rax]; add eax, [rax]; call [rax]; mov eax, ecx; int3
        for code in [&[0x8a, 0x20][..], &[0x03, 0x00], &[0xff, 0x10], &[0xcc]] {
            assert_eq!(skip(code), None, "{code:02x?}");
        }
        assert_eq!(skip(&[0x89, 0xc8]), None);
    }

    #[test]
    fn a_null_read_outside_the_interpreter_is_not_taken() {
        // SAFETY: both are plain data, valid zeroed.
        let (mut record, mut context): (EXCEPTION_RECORD, CONTEXT) =
            unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
        record.ExceptionCode = EXCEPTION_ACCESS_VIOLATION;
        record.ExceptionInformation[1] = 0x2c;
        let here = a_null_read_outside_the_interpreter_is_not_taken as fn() as usize as u64;
        context.Rip = here;
        assert!(!take(&record, &mut context));
        assert_eq!(context.Rip, here);
    }

    /// The title's LOAD, with the interpreter's head and size around it, run
    /// through the crash handler with the report's null address on its stack.
    #[test]
    fn the_interpreters_load_goes_on_past_a_null_pointer() {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            AddVectoredExceptionHandler, IMAGE_RUNTIME_FUNCTION_ENTRY,
            RemoveVectoredExceptionHandler, RtlAddFunctionTable, RtlDeleteFunctionTable,
        };
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
        };
        const STUB: usize = 0x7800;
        // SAFETY: a fresh block this test writes its code to; the stub keeps `r13`, which the
        // system's calling convention asks of it, and returns what the LOAD left in `edx`.
        unsafe {
            let code = VirtualAlloc(
                std::ptr::null(),
                0x8000,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            )
            .cast::<u8>();
            assert!(!code.is_null());
            let put =
                |at: usize, b: &[u8]| code.add(at).copy_from_nonoverlapping(b.as_ptr(), b.len());
            put(0, &HEAD);
            put(LOAD_AT, &LOAD);
            put(LOAD_AT + LOAD.len(), &[0x89, 0xd0, 0xc3]); // mov eax, edx; ret
            put(STUB, &[0x41, 0x55, 0x49, 0x89, 0xcd, 0xe8]); // push r13; mov r13, rcx; call LOAD
            put(
                STUB + 6,
                &(LOAD_AT as i32 - (STUB as i32 + 10)).to_le_bytes(),
            );
            put(STUB + 10, &[0x41, 0x5d, 0xc3]); // pop r13; ret
            let table = Box::leak(Box::new([
                std::mem::zeroed::<IMAGE_RUNTIME_FUNCTION_ENTRY>(),
            ]));
            table[0].EndAddress = SIZE;
            table[0].Anonymous.UnwindInfoAddress = 0x7ff0;
            assert!(RtlAddFunctionTable(table.as_ptr(), 1, code as u64));
            let handler = AddVectoredExceptionHandler(0, Some(crate::crash::handler));
            let run: extern "system" fn(*const usize) -> u32 = std::mem::transmute(code.add(STUB));
            let value = 7u32;
            for (address, gives) in [(&raw const value as usize, 7), (0x2c, 0), (0, 0)] {
                let script = [0usize, 0, 0, 0, 0, 0, 0, address];
                let top = script.as_ptr().add(script.len()) as usize;
                assert_eq!(run(&top), gives, "{address:#x}");
            }
            RemoveVectoredExceptionHandler(handler);
            RtlDeleteFunctionTable(table.as_ptr());
        }
    }
}
