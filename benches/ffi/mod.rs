//! 7-Zip's LZMA2 decoder through FFI: the bench/test oracle behind
//! `--features ffi-anchor` (compiled by build.rs from the `external/7zip`
//! submodule). Shared by `benches/ffi_anchor.rs` and `tests/ffi_oracle.rs`.
#![allow(dead_code)]

use std::path::Path;

extern "C" {
    fn jz_c_lzma2_decode(
        dest: *mut u8,
        dest_len: *mut usize,
        src: *const u8,
        src_len: *mut usize,
        prop: u8,
        status: *mut i32,
    ) -> i32;
    #[cfg(jz_asm_anchor)]
    fn jz_asm_lzma2_decode(
        dest: *mut u8,
        dest_len: *mut usize,
        src: *const u8,
        src_len: *mut usize,
        prop: u8,
        status: *mut i32,
    ) -> i32;
}

/// One raw LZMA2 stream as `scripts/ffi_streams.py` writes it.
pub struct Stream {
    pub name: String,
    pub prop: u8,
    pub size: usize,
    pub data: Vec<u8>,
}

pub fn load(path: &Path) -> Stream {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let size = u64::from_le_bytes(b[1..9].try_into().unwrap()) as usize;
    Stream {
        name: path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .trim_end_matches(".l2")
            .to_string(),
        prop: b[0],
        size,
        data: b[9..].to_vec(),
    }
}

/// Every `*.l2` under `$LAZIPPIER_FFI_STREAMS` (sorted), or none.
pub fn streams() -> Vec<Stream> {
    let Ok(dir) = std::env::var("LAZIPPIER_FFI_STREAMS") else {
        return Vec::new();
    };
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "l2"))
        .collect();
    paths.sort();
    paths.iter().map(|p| load(p)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leg {
    /// 7-Zip's portable C (`LzmaDec.c` + `Lzma2Dec.c`, -O2).
    C,
    /// The same with `Asm/arm64/LzmaDecOpt.S` (aarch64 only): what 7zz runs.
    Asm,
    /// The same engine over lazippy's public fan-out walks (A/B arm).
    Fan,
    /// xzippy's production decode (`decode::decode_7z`).
    Ours,
}

impl Leg {
    pub fn all() -> Vec<Leg> {
        let mut v = vec![Leg::C];
        if cfg!(jz_asm_anchor) {
            v.push(Leg::Asm);
        }
        if std::env::var_os("LAZIPPIER_FFI_FAN").is_some() {
            v.push(Leg::Fan);
        }
        v.push(Leg::Ours);
        v
    }
    pub fn name(self) -> &'static str {
        match self {
            Leg::C => "c",
            Leg::Asm => "asm",
            Leg::Fan => "fan",
            Leg::Ours => "ours",
        }
    }
}

/// Decode `s` through 7-Zip into `out` (resized to `s.size`). Panics on any
/// error or short output: the oracle streams are all valid.
pub fn seven_zip(leg: Leg, s: &Stream, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(s.size);
    let mut dest_len = s.size;
    let mut src_len = s.data.len();
    let mut status = 0i32;
    // Safety: dest has `s.size` bytes of capacity and src_len bytes of input;
    // the C writes at most dest_len bytes and reads at most src_len.
    let res = unsafe {
        let f = match leg {
            Leg::C => jz_c_lzma2_decode,
            #[cfg(jz_asm_anchor)]
            Leg::Asm => jz_asm_lzma2_decode,
            _ => unreachable!("{leg:?} is not a 7-Zip leg"),
        };
        f(
            out.as_mut_ptr(),
            &mut dest_len,
            s.data.as_ptr(),
            &mut src_len,
            s.prop,
            &mut status,
        )
    };
    assert_eq!(res, 0, "{}: 7-Zip {leg:?} SRes {res}", s.name);
    assert_eq!(dest_len, s.size, "{}: 7-Zip {leg:?} short output", s.name);
    // Safety: the C initialized exactly dest_len bytes.
    unsafe { out.set_len(dest_len) };
}

pub fn ours(s: &Stream) -> Vec<u8> {
    xzippy::decode::decode_7z(&s.data, &[s.prop], s.size as u64)
        .unwrap_or_else(|e| panic!("{}: xzippy {e}", s.name))
}

pub fn decode(leg: Leg, s: &Stream, out: &mut Vec<u8>) {
    match leg {
        Leg::Ours => *out = ours(s),
        Leg::Fan => {
            *out = xzippy::decode::decode_7z_lazippy_fanout(&s.data, &[s.prop], s.size as u64)
                .unwrap_or_else(|e| panic!("{}: fan {e}", s.name))
        }
        _ => seven_zip(leg, s, out),
    }
}
