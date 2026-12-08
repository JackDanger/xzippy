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
    fn jz_xz_lzma2_decode(
        dest: *mut u8,
        dest_len: usize,
        src: *const u8,
        src_len: usize,
        dict: u32,
    ) -> i32;
    fn jz_xz_lzma2_encode(
        src: *const u8,
        src_len: usize,
        dict: u32,
        preset: u32,
        dest: *mut u8,
        dest_cap: usize,
        dest_len: *mut usize,
    ) -> i32;
    fn jz_7z_lzma2_encode(
        src: *const u8,
        src_len: usize,
        dict: u32,
        level: i32,
        props_out: *mut u8,
        dest: *mut u8,
        dest_cap: usize,
        dest_len: *mut usize,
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
    /// xz 5.6.x (liblzma): the lzma2 decoder chains (`lzma_decoder.c` +
    /// `lzma2_decoder.c` over `lz_decoder.c`'s dict).
    Xz,
    /// The same engine over lazippy's public fan-out walks (A/B arm).
    Fan,
    /// xzippy's production decode (`decode::decode_7z`).
    Ours,
}

impl Leg {
    pub fn all() -> Vec<Leg> {
        let mut v = vec![Leg::C, Leg::Xz];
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
            Leg::Xz => "xz",
            Leg::Fan => "fan",
            Leg::Ours => "ours",
        }
    }
}

/// Decode `s` through 7-Zip into `out` (resized to `s.size`). Panics on any
/// error or short output: the oracle streams are all valid.
pub fn seven_zip(leg: Leg, s: &Stream, out: &mut Vec<u8>) {
    assert!(
        matches!(leg, Leg::C | Leg::Asm),
        "{leg:?} is not a 7-Zip leg"
    );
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
            _ => unreachable!(),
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

/// Decode `s` through xz 5.6.x's liblzma raw LZMA2 decoder chain
/// (`lzma2_decoder.c` -> `lzma_decoder.c` over `lz_decoder.c`) into `out`.
pub fn xz(s: &Stream, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(s.size);
    let prop = s.prop;
    let dict = xzippy::decode::props_byte_to_dict_size(prop)
        .unwrap_or_else(|e| panic!("{}: props byte {prop}: {e}", s.name)) as u32;
    // Safety: dest has `s.size` bytes of capacity, src `s.data.len()`; the C
    // fills dest up to its size argument.
    let res = unsafe {
        jz_xz_lzma2_decode(
            out.as_mut_ptr(),
            s.size,
            s.data.as_ptr(),
            s.data.len(),
            dict,
        )
    };
    assert_eq!(res, 0, "{}: xz decode res {res}", s.name);
    // Safety: the C filled exactly s.size bytes (the shim asserts out_pos == dest_len).
    unsafe { out.set_len(s.size) };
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
        Leg::Xz => xz(s, out),
        _ => seven_zip(leg, s, out),
    }
}

// ---- the encode grid (the confidence-audit encode direction) ----

/// One raw encode input, as `LAZIPPIER_FFI_INPUTS` names it.
pub struct Input {
    pub name: String,
    pub data: Vec<u8>,
}

/// Every regular file under `$LAZIPPIER_FFI_INPUTS` (sorted by name),
/// or none.
pub fn inputs() -> Vec<Input> {
    let Ok(dir) = std::env::var("LAZIPPIER_FFI_INPUTS") else {
        return Vec::new();
    };
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && !p.extension().is_some_and(|x| x == "l2"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| {
            let data = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            Input {
                name: p.file_name().unwrap().to_string_lossy().to_string(),
                data,
            }
        })
        .collect()
}

/// The matched envelope: every leg at the dictionary the props byte names
/// (the census cell's 1 MiB), each competitor at its own level-5 ladder
/// value (7-Zip `LzmaEncProps` level 5; liblzma `lzma_lzma_preset` 5), ours
/// at its two production backends' own defaults (`Wrapper` = the
/// lzma-rust2 preset-6 writer; `NativePriced` = lazippy's priced tier at
/// the route's pinned depth).
pub const CENSUS_DICT: u32 = 1 << 20;
pub const XZ_PRESET: u32 = 5;
pub const SEVEN_ZIP_LEVEL: i32 = 5;

/// One named encode backend of the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncLeg {
    /// 7-Zip's C encoder (`LzmaEnc.c` + `Lzma2Enc.c` + `LzFind.c`, Z7_ST).
    Seven,
    /// xz 5.6.x's liblzma raw LZMA2 encoder (`lzma2_encoder.c` over
    /// `lzma_encoder.c` / `lz_encoder.c`).
    Xz,
    /// xzippy's production default backend: the lzma-rust2 `Lzma2Writer`.
    OursWrapper,
    /// xzippy's production native backend: the persistent orchestration on
    /// lazippy's priced parse tier.
    OursNative,
}

impl EncLeg {
    pub fn all() -> Vec<EncLeg> {
        vec![
            EncLeg::Seven,
            EncLeg::Xz,
            EncLeg::OursWrapper,
            EncLeg::OursNative,
        ]
    }
    pub fn name(self) -> &'static str {
        match self {
            EncLeg::Seven => "7z",
            EncLeg::Xz => "xz",
            EncLeg::OursWrapper => "ours-wrap",
            EncLeg::OursNative => "ours-native",
        }
    }
}

/// Encode `input` through one leg; returns the `[props byte][stream]`
/// shape every leg produces (the `x2`/bench convention `encode_7z` owns).
/// Every leg rides the same effective dictionary (the props byte's own
/// size) so the envelope is matched.
pub fn encode(leg: EncLeg, input: &Input, dict_size: u32) -> Vec<u8> {
    let props = xzippy::encode::dict_size_to_props_byte(dict_size);
    let dict = xzippy::decode::props_byte_to_dict_size(props)
        .unwrap_or_else(|e| panic!("props byte {props}: {e}")) as u32;
    match leg {
        EncLeg::OursWrapper | EncLeg::OursNative => {
            let backend = match leg {
                EncLeg::OursWrapper => xzippy::encode::EncodeBackend::Wrapper,
                _ => xzippy::encode::EncodeBackend::NativePriced,
            };
            let (props, stream) =
                xzippy::encode::encode_7z_with_backend(&input.data, dict, backend)
                    .unwrap_or_else(|e| panic!("{}: ours {backend:?} {e}", input.name));
            let mut out = props;
            out.extend_from_slice(&stream);
            out
        }
        EncLeg::Xz => {
            let mut out = vec![0u8; input.data.len() * 2 + 4097 + 1];
            let mut written = 0usize;
            // Safety: dest has out.len() - 1 bytes of room; the C writes at
            // most that (LZMA_BUF_ERROR otherwise) and reads src_len.
            let res = unsafe {
                jz_xz_lzma2_encode(
                    input.data.as_ptr(),
                    input.data.len(),
                    dict,
                    XZ_PRESET,
                    out.as_mut_ptr().add(1),
                    out.len() - 1,
                    &mut written,
                )
            };
            assert_eq!(
                res,
                0,
                "{}: xz encode res {res} (in {} B, cap {})",
                input.name,
                input.data.len(),
                out.len() - 1
            );
            assert!(written < out.len(), "{}: xz encode overrun", input.name);
            out[0] = props;
            out.truncate(written + 1);
            out
        }
        EncLeg::Seven => {
            let mut out = vec![0u8; input.data.len() * 2 + 4097 + 1];
            let mut written = 0usize;
            // Safety: the C fills one props byte at dest[0] and `written`
            // stream bytes at dest + 1, within the allocation.
            let res = unsafe {
                jz_7z_lzma2_encode(
                    input.data.as_ptr(),
                    input.data.len(),
                    dict,
                    SEVEN_ZIP_LEVEL,
                    out.as_mut_ptr(),
                    out.as_mut_ptr().add(1),
                    out.len() - 1,
                    &mut written,
                )
            };
            assert_eq!(res, 0, "{}: 7-Zip encode SRes {res}", input.name);
            assert!(written < out.len(), "{}: 7-Zip encode overrun", input.name);
            out.truncate(written + 1);
            out
        }
    }
}

/// The grid's byte-identity gate: every leg's `[props][stream]` decodes
/// back to the bytes it was given, through xzippy's own production decoder.
pub fn assert_round_trip(leg: EncLeg, input: &Input, dict: u32) {
    let produced = encode(leg, input, dict);
    let (props, stream) = (produced[0], &produced[1..]);
    let back = xzippy::decode::decode_7z(stream, &[props], input.data.len() as u64)
        .unwrap_or_else(|e| panic!("{}: {leg:?} re-decode {e}", input.name));
    assert_eq!(
        back, input.data,
        "{}: {leg:?} output does not round-trip",
        input.name
    );
}
