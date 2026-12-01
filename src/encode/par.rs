//! Chunk-parallel LZMA2 encode — measured prototype, env-knob gated (perf/par-encode).
//!
//! [`encode_7z`](super::encode_7z) gains an opt-in path that splits the input at
//! chunk boundaries and encodes the fragments **concurrently with the per-chunk
//! encode path `encode_7z` runs today**: feature off, that is the `lzma-rust2`
//! `Lzma2Writer` wrapper over each fragment; under the `native-lzma2-encode`
//! feature, the persistent priced orchestration over each fragment. The
//! fragments splice back into one LZMA2 chunk stream: a fragment encoded
//! through a fresh writer opens with that writer's dict-reset head — the
//! `0xE0`-family LZMA control (props + state reset + dict reset, the props
//! byte riding per the `>= 0xC0` rule) or the `0x01` uncompressed head — and
//! ends with the sole `0x00` end marker, which the splice strips; the
//! assembled stream ends with one final `0x00`. The decode-side chunk walk
//! ([`crate::decode`]) already owns exactly that sequence: a splice boundary
//! is a dict-reset chunk head, the shape the walker's `window_pos` rewind and
//! `need_props` bookkeeping handle (xzippy #5's receipt).
//!
//! ## Knob (the documented contract)
//!
//! The prototype opts in through environment, not a cargo feature: the census
//! correctness bands (xzippy's `native_encode`/`priced_route`/
//! `native_persistent` suites, wrapper-referenced) gate the *same binary*
//! with and without the path engaged, without feature-rebuild drift, and the
//! 7zippy oracle battery exercises the identical artifact. One env var
//! engages it, one re-sizes it:
//!
//! - `XZIPPY_PAR_THREADS` ([`PAR_ENV_THREADS`]) = a positive thread count:
//!   chunk-parallel encode with at most that many workers over the fragment
//!   set (`1` = the sequential shape of the same split — pinned byte-equal
//!   below). Unset, empty, or unparseable values leave `encode_7z` on its
//!   legacy single-stream path entirely.
//! - `XZIPPY_PAR_CHUNK` ([`PAR_ENV_CHUNK`]) = the fragment size in bytes,
//!   clamped up to [`CHUNK_SIZE_MIN`]; unset rides [`default_chunk_size`].
//!
//! Deliberately *not* in the prototype (the honest residue): the "warm dict"
//! variant — fragments handed one shared dict window across boundaries —
//! would need the per-chunk orchestration to seed a fresh encoder with built
//! dictionary contents, which neither route supports standalone today; and a
//! worker pool capping the total thread count against the caller's own
//! fan-out (the census CLI fans files out one folder per file, so a file's
//! fragment workers can oversubscribe its cores).

use std::env;

use crate::error::{XzippyError, XzippyResult};

/// The env knob that engages chunk-parallel encode: set to a positive
/// thread count, e.g. `XZIPPY_PAR_THREADS=4`.
pub const PAR_ENV_THREADS: &str = "XZIPPY_PAR_THREADS";

/// The env knob that resizes the encode fragments (bytes, floor
/// [`CHUNK_SIZE_MIN`]); unset rides [`default_chunk_size`].
pub const PAR_ENV_CHUNK: &str = "XZIPPY_PAR_CHUNK";

/// Fragment-size floor: one uncompressed-chunk span. Fragments below this
/// would pay one chunk header per few hundred input bytes — the parallel
/// shape's intent is multi-dict slabs, not byte-granular fan-out.
pub const CHUNK_SIZE_MIN: usize = 64 << 10;

/// The fragment size when no env knob names one: `max(4 MiB, 2 × dict)` —
/// 4 MiB at the census's 1 MiB dictionary, so every position beyond the dict
/// offset keeps a full dict of history.
pub fn default_chunk_size(dict_size: u32) -> usize {
    (4 << 20).max(2usize.saturating_mul(dict_size as usize))
}

/// The parsed chunk-parallel config: worker-thread ceiling for one encode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ParConfig {
    pub threads: usize,
}

/// `Some(config)` when the [`PAR_ENV_THREADS`]-named env value parses to a
/// positive thread count; `None` leaves `encode_7z` on its legacy
/// single-stream path (byte-identical behavior there is a pinned test).
pub(crate) fn config_from_env() -> Option<ParConfig> {
    threads_from(env::var(PAR_ENV_THREADS).ok().as_deref()).map(|threads| ParConfig { threads })
}

/// The thread knob's parse rule: trimmed, `>= 1`. Env-independent (tests pin
/// this shape directly; mutating process env from tests races the suites).
fn threads_from(value: Option<&str>) -> Option<usize> {
    let text = value?.trim();
    if text.is_empty() {
        return None;
    }
    let threads: usize = text.parse().ok()?;
    (threads >= 1).then_some(threads)
}

/// The fragment size the parallel route splits `input` at: the
/// [`PAR_ENV_CHUNK`]-named env value clamped up to [`CHUNK_SIZE_MIN`], else
/// [`default_chunk_size`]. The [`super`] router calls this once per encode.
pub(crate) fn chunk_size_for(dict_size: u32) -> usize {
    env::var(PAR_ENV_CHUNK)
        .ok()
        .as_deref()
        .and_then(chunk_from)
        .unwrap_or_else(|| default_chunk_size(dict_size))
}

/// The chunk knob's parse rule (floors at [`CHUNK_SIZE_MIN`]).
fn chunk_from(value: &str) -> Option<usize> {
    let chunk: usize = value.trim().parse().ok()?;
    Some(chunk.max(CHUNK_SIZE_MIN))
}

/// Encode `input` into a raw LZMA2 chunk stream with the fragments encoded
/// concurrently — the router knob's callee, same return contract as
/// [`super::encode_7z`]: the 1-byte props blob + the LZMA2 stream.
///
/// `threads` caps the worker count (`1` = the sequential shape of the same
/// split); `chunk_size` names the fragment span. Fragment props resolve the
/// same way the legacy route resolves them ([`super::resolve_7z_props`]).
///
/// # Errors
/// The fragment route's own errors propagate (the splice itself cannot fail).
pub(crate) fn encode_7z_parallel(
    input: &[u8],
    dict_size: u32,
    threads: usize,
    chunk_size: usize,
) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    let (props_byte, effective_dict) = super::resolve_7z_props(dict_size)?;
    let stream = encode_stream_parallel(input, effective_dict, threads, chunk_size)?;
    Ok((vec![props_byte], stream))
}

/// The parallel LZMA2 stream builder. `dict_size` is the *effective*
/// (props-byte-rounded) dictionary the fragment encoders match against.
fn encode_stream_parallel(
    input: &[u8],
    dict_size: u32,
    threads: usize,
    chunk_size: usize,
) -> XzippyResult<Vec<u8>> {
    let chunk = chunk_size.max(CHUNK_SIZE_MIN);
    let chunks: Vec<&[u8]> = input.chunks(chunk).collect();
    // Contiguous equal-width slabs: worker w encodes fragments
    // `[w*per_worker, (w+1)*per_worker)` in chunk order, so arbitrary thread
    // scheduling never perturbs the assembled stream — each worker's own
    // slab concatenation joins 1:1 into input order.
    let workers = threads.max(1).min(chunks.len()).max(1);
    let per_worker = chunks.len().div_ceil(workers);
    let mut slabs: Vec<Result<Vec<u8>, XzippyError>> = Vec::with_capacity(workers);
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for worker in 0..workers {
            // Clamp so a tail worker with an empty slab range stays a
            // no-op (5 fragments over 4 workers leaves worker 3 empty).
            let from = (worker * per_worker).min(chunks.len());
            let to = ((worker + 1) * per_worker).min(chunks.len()).max(from);
            // Peeled off per worker so no shared structure moves into more
            // than one closure (the fragment slices themselves are `Copy`).
            let slab_fragments: Vec<&[u8]> = chunks[from..to].to_vec();
            handles.push(scope.spawn(move || {
                let mut slab = Vec::new();
                for piece in slab_fragments {
                    let fragment = super::encode_fragment(piece, dict_size)?;
                    // Each fragment ends in its own 0x00 marker; the splice
                    // drops it and the caller appends the one 0x00.
                    slab.extend_from_slice(&fragment[..fragment.len() - 1]);
                }
                Ok(slab)
            }));
        }
        for handle in handles {
            slabs.push(handle.join().unwrap_or_else(|panicked| {
                Err(XzippyError::Backend(format!(
                    "chunk-parallel encode worker crashed: {panicked:?}"
                )))
            }));
        }
    });
    let mut out = Vec::with_capacity(input.len() / 2 + 16);
    for slab in slabs {
        out.extend_from_slice(&slab?);
    }
    // The sole 0x00 end marker terminates the assembled stream.
    out.push(0x00);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_knob_parse_rule() {
        assert_eq!(threads_from(Some("4")), Some(4));
        assert_eq!(threads_from(Some("1")), Some(1));
        assert_eq!(
            threads_from(Some(" 4 ")),
            Some(4),
            "env whitespace tolerated"
        );
        assert_eq!(threads_from(None), None, "unset stays legacy");
        assert_eq!(threads_from(Some("")), None, "empty stays legacy");
        assert_eq!(threads_from(Some("x")), None, "junk stays legacy");
        assert_eq!(
            threads_from(Some("0")),
            None,
            "zero threads is not a config"
        );
    }

    #[test]
    fn chunk_knob_floor() {
        assert_eq!(chunk_from("1048576"), Some(1 << 20));
        assert_eq!(
            chunk_from("999"),
            Some(CHUNK_SIZE_MIN),
            "floor clamps tiny slabs"
        );
        assert_eq!(chunk_from("x"), None, "junk rides the default");
    }

    #[test]
    fn default_chunk_size_rides_dict() {
        assert_eq!(
            default_chunk_size(1 << 20),
            4 << 20,
            "census: 4 MiB over 2x1 MiB"
        );
        assert_eq!(default_chunk_size(8 << 20), 16 << 20, "2x8 MiB dict wins");
        assert_eq!(
            default_chunk_size(u32::MAX),
            8_589_934_590,
            "saturating, no 32-bit overflow"
        );
    }
}
