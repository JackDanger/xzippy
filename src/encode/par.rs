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
//! - `XZIPPY_PAR_WARM` ([`PAR_ENV_WARM`]) = `1` engages the warm-dict
//!   fragment hand-off: fragment N's encoder opens on a preset dictionary
//!   built from the input's own bytes before the fragment (the last
//!   `min(start, dict_size)` of `input` — the previous fragment's window
//!   contents, static, no encoder state hand-off), and the fragment's
//!   writer opens on the dict-PRESERVED continuity heads (first LZMA chunk
//!   `0xC0`-family, incompressible heads `0x02`) instead of dict-reset
//!   heads. Warm needs the parallel framing engaged and the chunk span on
//!   a 16-byte grid (clamped); with it off — or under the
//!   `native-lzma2-encode` feature whose route has no preset-dict surface
//!   yet — every fragment stays self-contained exactly as below.
//!
//! ## The cross-file fragment queue (census v15's granularity lesson)
//!
//! A worker pool capping the total thread count against the caller's own
//! fan-out ran per FILE: the census CLI fans files out one folder per file,
//! so the #58-era coordinator keeps `ceil(cpus/par)` file jobs whose chunk
//! threads serialize what single-threaded file jobs would have overlapped
//! (census v15: 1.66→1.80 at the 2-CPU row on the 8-file bundle shape).
//! [`encode_batch_parallel`] is the measured fix: the whole `encode_7z`
//! call's file set (through the public
//! [`super::encode_7z_with_fragment_queue`]) hands ONE fragment-granular
//! queue to up to `threads` workers, and workers interleave different
//! files' fragments at the tail. Only the scheduling moves — fragments stay
//! self-contained per-file sub-streams with the same splice semantics, so
//! the archive bytes are identical (pinned by the byte-splice tests).

use std::env;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::error::{XzippyError, XzippyResult};

/// The env knob that engages chunk-parallel encode: set to a positive
/// thread count, e.g. `XZIPPY_PAR_THREADS=4`.
pub const PAR_ENV_THREADS: &str = "XZIPPY_PAR_THREADS";

/// The env knob that resizes the encode fragments (bytes, floor
/// [`CHUNK_SIZE_MIN`]); unset rides [`default_chunk_size`].
pub const PAR_ENV_CHUNK: &str = "XZIPPY_PAR_CHUNK";

/// The env knob that engages the warm-dict fragment hand-off: set to `1`
/// (with the parallel framing engaged) to seed each non-first fragment's
/// encoder with the input's own preceding bytes and emit dict-preserving
/// continuity heads.
pub const PAR_ENV_WARM: &str = "XZIPPY_PAR_WARM";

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

/// The parsed chunk-parallel config: worker-thread ceiling for one encode,
/// and whether fragments seed warm dictionaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ParConfig {
    pub threads: usize,
    pub warm: bool,
}

/// `Some(config)` when the [`PAR_ENV_THREADS`]-named env value parses to a
/// positive thread count; `None` leaves `encode_7z` on its legacy
/// single-stream path (byte-identical behavior there is a pinned test).
pub(crate) fn config_from_env() -> Option<ParConfig> {
    let threads = threads_from(env::var(PAR_ENV_THREADS).ok().as_deref())?;
    Some(ParConfig {
        threads,
        warm: warm_from(env::var(PAR_ENV_WARM).ok().as_deref()),
    })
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

/// The warm knob's parse rule: exactly `1` engages seeding; everything else
/// (unset, empty, junk, `0`) stays off. Env-independent like the other
/// parsers.
fn warm_from(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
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

/// One finished fragment: its queue index and the stream (or error) its
/// encode produced.
type FinishedFragment = (usize, Result<Vec<u8>, XzippyError>);

/// The chunk knob's parse rule (floors at [`CHUNK_SIZE_MIN`]).
fn chunk_from(value: &str) -> Option<usize> {
    let chunk: usize = value.trim().parse().ok()?;
    Some(chunk.max(CHUNK_SIZE_MIN))
}

/// Encode `input` into a raw LZMA2 chunk stream with the fragments encoded
/// concurrently, every fragment self-contained (cold, dict-reset head) —
/// the returned stream bytes equal what the legacy route splices. The
/// 1-byte props blob + stream contract of [`super::encode_7z`] applies.
///
/// `threads` caps the worker count (`1` = the sequential shape of the same
/// split); `chunk_size` names the fragment span. Fragment props resolve the
/// same way the legacy route resolves them ([`super::resolve_7z_props`]).
///
/// # Errors
/// The fragment route's own errors propagate (the splice itself cannot fail).
#[cfg(test)]
pub(crate) fn encode_7z_parallel(
    input: &[u8],
    dict_size: u32,
    threads: usize,
    chunk_size: usize,
) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    encode_7z_parallel_config(input, dict_size, threads, chunk_size, false)
}

/// The warm-dict variant of [`encode_7z_parallel`]: interior fragments seed
/// their encoder with the input's own preceding bytes and open on the
/// dict-PRESERVED continuity heads; the first fragment (and every framer's
/// stream start) stays the dict-reset self-contained shape. Decodable
/// wherever cold fragments decode — the continuity families are the LZMA2
/// grammar's own.
///
/// # Errors
/// The fragment route's own errors propagate (the splice itself cannot fail).
#[cfg(test)]
pub(crate) fn encode_7z_warm_parallel(
    input: &[u8],
    dict_size: u32,
    threads: usize,
    chunk_size: usize,
) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    encode_7z_parallel_config(input, dict_size, threads, chunk_size, true)
}

/// The router's callee (`encode_7z` under the env knobs): props pair +
/// parallel (optionally warm) stream for one input.
pub(crate) fn encode_7z_from_config(
    input: &[u8],
    dict_size: u32,
    config: ParConfig,
    chunk_size: usize,
) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    encode_7z_parallel_config(input, dict_size, config.threads, chunk_size, config.warm)
}

/// The per-file route's body: resolve the props pair, then splice the
/// (cold or warm) fragment queue over the one input.
fn encode_7z_parallel_config(
    input: &[u8],
    dict_size: u32,
    threads: usize,
    chunk_size: usize,
    warm: bool,
) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    let (props_byte, effective_dict) = super::resolve_7z_props(dict_size)?;
    let stream =
        encode_batch_parallel(&[input], effective_dict, threads, chunk_size, warm)?.remove(0);
    Ok((vec![props_byte], stream))
}

/// The fragment-queue LZMA2 stream builder over a whole file batch —
/// `files`' fragment lists (file order, then fragment order) form ONE queue,
/// and up to `threads` workers pull fragment jobs off it: workers interleave
/// different files' fragments at the tail instead of every file owning its
/// own worker group (the census v15 lesson — with the CPU budget all inside
/// one file job's chunk threads, the single-threaded file jobs' overlap is
/// lost). Returns one finished LZMA2 stream per file, in input order.
///
/// The queue decides only who encodes what, never what the bytes are: the
/// fragment list each file splits at is the single-file route's own, every
/// fragment encodes self-contained through the same per-chunk path
/// ([`super::encode_fragment`], one dict-reset head per fragment, the
/// splice dropping each fragment's trailing `0x00`), and reassembly goes by
/// fragment index — arbitrary thread scheduling cannot perturb the
/// assembled streams (the byte-splice tests pin batched == per-file).
///
/// `warm` engages the warm-dict hand-off: interior fragments of each file
/// encode on a preset dictionary holding `min(start, dict_size)` bytes of
/// the file right before the fragment — the previous fragments' window
/// contents, static input knowledge, no encoder state hand-off — and the
/// fragment's fresh writer opens on dict-PRESERVED continuity heads (first
/// LZMA chunk `0xC0`-family, incompressible heads `0x02`). The split grid
/// clamps to a 16-byte multiple there: the seed positions the encoder
/// counts must agree with the decoder's continuing window position through
/// every context mask (`lp`/`pb` ≤ 4 → masks ≤ 15), and dict sizes off the
/// props byte are multiples of 4096; a seed spanning the whole prefix (the
/// props byte riding 40) makes the positions agree exactly, grid-free.
/// Fragments never seed across a file boundary: each file is its own
/// folder and its own LZMA2 stream.
pub(crate) fn encode_batch_parallel(
    files: &[&[u8]],
    dict_size: u32,
    threads: usize,
    chunk_size: usize,
    warm: bool,
) -> XzippyResult<Vec<Vec<u8>>> {
    let mut chunk = chunk_size.max(CHUNK_SIZE_MIN);
    if warm {
        chunk &= !15;
    }
    // The whole call's fragment list as flat slices, exactly the spans
    // `input.chunks(chunk)` yields per file — the batched route's fragment
    // boundaries are the per-file route's boundaries, batchwide.
    let mut fragments: Vec<&[u8]> = Vec::with_capacity(files.len());
    // The per-fragment warm seeds, aligned by queue index: `None` for each
    // file's first fragment, the file's own preceding bytes (capped at the
    // dict window) for the others.
    let mut seeds: Vec<Option<&[u8]>> = Vec::with_capacity(files.len());
    let mut file_fragment_counts: Vec<usize> = Vec::with_capacity(files.len());
    for file in files {
        let mut start = 0usize;
        for fragment in file.chunks(chunk) {
            fragments.push(fragment);
            seeds.push(if warm && start > 0 {
                let seed_len = start.min(dict_size as usize);
                Some(&file[start - seed_len..start])
            } else {
                None
            });
            start += fragment.len();
        }
        file_fragment_counts.push(start.div_ceil(chunk));
    }
    if fragments.is_empty() {
        // Every file empty: an LZMA2 stream is just its end marker.
        return Ok(files.iter().map(|_| vec![0x00]).collect());
    }
    let total = fragments.len();
    // Workers cap at the fragment count (a worker with no fragment left is
    // a wasted spawn); `1` = the sequential shape of the same queue.
    let workers = threads.max(1).min(total).max(1);
    let next = AtomicUsize::new(0);
    // One finished-fragment list per worker, reassembled by index after the
    // scope joins — the pull order is whatever the scheduler interleaved,
    // the splice order never is.
    let mut claimed: Vec<Vec<FinishedFragment>> = Vec::with_capacity(workers);
    let mut crashed: Option<String> = None;
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            handles.push(scope.spawn(|| {
                let mut done: Vec<FinishedFragment> = Vec::new();
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= total {
                        break;
                    }
                    let fragment =
                        super::encode_fragment(fragments[index], dict_size, seeds[index]);
                    done.push((index, fragment));
                }
                done
            }));
        }
        for handle in handles {
            claimed.push(match handle.join() {
                Ok(done) => done,
                Err(panicked) => {
                    if crashed.is_none() {
                        crashed = Some(format!("fragment-queue worker crashed: {panicked:?}"));
                    }
                    Vec::new()
                }
            });
        }
    });
    if let Some(message) = crashed {
        // A crashed worker lost whatever fragments it had claimed, so the
        // batch's streams cannot be completed honestly.
        return Err(XzippyError::Backend(message));
    }
    let mut finished: Vec<FinishedFragment> = Vec::with_capacity(total);
    for done in claimed {
        finished.extend(done);
    }
    finished.sort_unstable_by_key(|(index, _)| *index);
    // Reassemble per file. Fragment errors propagate with the first file
    // order's error (the per-file route's slab order propagated the same
    // way); the slice ends behind the last fragment exactly.
    let mut it = finished.into_iter();
    let mut streams = Vec::with_capacity(files.len());
    for (file, &count) in files.iter().zip(&file_fragment_counts) {
        let mut stream = Vec::with_capacity(file.len() / 2 + 16);
        for _ in 0..count {
            let (_, fragment) = it.next().expect("every fragment index was claimed");
            let fragment = fragment?;
            // Each fragment ends in its own 0x00 marker; the splice drops
            // it and the caller appends the one 0x00.
            stream.extend_from_slice(&fragment[..fragment.len() - 1]);
        }
        stream.push(0x00);
        streams.push(stream);
    }
    Ok(streams)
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
    fn warm_knob_parse_rule() {
        assert!(warm_from(Some("1")));
        assert!(warm_from(Some(" 1 ")), "env whitespace tolerated");
        assert!(!warm_from(None), "unset stays cold");
        assert!(!warm_from(Some("")), "empty stays cold");
        assert!(!warm_from(Some("x")), "junk stays cold");
        assert!(!warm_from(Some("0")), "zero is off");
        assert!(!warm_from(Some("2")), "anything but 1 is off");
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
