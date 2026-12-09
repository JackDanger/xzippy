//! Build script for xzippy.
//!
//! Idempotently installs git hooks from scripts/ into .git/hooks/ on every
//! `cargo build`. The hooks enforce formatting and prevent direct pushes to main.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=scripts/pre-commit");
    println!("cargo:rerun-if-changed=scripts/pre-push");
    println!("cargo::rustc-check-cfg=cfg(jz_asm_anchor)");
    install_git_hooks();
    #[cfg(feature = "ffi-anchor")]
    ffi_anchor::build();
}

/// `--features ffi-anchor`: compile 7-Zip's LZMA2 decoder (the vendored
/// `external/7zip` submodule) as the bench/test oracle. Two variants: the
/// portable C, and on aarch64 the same C with `Asm/arm64/LzmaDecOpt.S` (the
/// shape the 7zz arm64 binary ships). Never part of the production crate.
#[cfg(feature = "ffi-anchor")]
mod ffi_anchor {
    use std::path::Path;

    pub fn build() {
        let c_dir = Path::new("external/7zip/C");
        if !c_dir.join("LzmaDec.c").exists() {
            panic!(
                "ffi-anchor needs the 7-Zip sources: \
                 git submodule update --init --depth 1 external/7zip"
            );
        }
        let xz_dir = Path::new("external/xz/src/liblzma");
        if !xz_dir.join("lzma/lzma2_decoder.c").exists() {
            panic!(
                "ffi-anchor needs the xz 5.6.x sources: \
                 git submodule update --init --depth 1 external/xz"
            );
        }
        println!("cargo:rerun-if-changed=benches/ffi");
        let base = || {
            let mut b = cc::Build::new();
            b.include(c_dir).opt_level(2).warnings(false);
            b
        };
        base()
            .file("benches/ffi/lzma2_c.c")
            .compile("jz_7zip_lzma2_c");
        let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        if arch == "aarch64" {
            println!("cargo:rustc-cfg=jz_asm_anchor");
            base()
                .define("Z7_LZMA_DEC_OPT", None)
                .file("benches/ffi/lzma2_asm.c")
                .file("external/7zip/Asm/arm64/LzmaDecOpt.S")
                .include("external/7zip/Asm/arm64")
                .compile("jz_7zip_lzma2_asm");
        }
        // 7-Zip's encode side: LzmaEnc.c + Lzma2Enc.c + LzFind.c
        // single-threaded (Z7_ST), the encoder the 7zz binary ships.
        base()
            .define("Z7_ST", None)
            .file("external/7zip/C/LzmaEnc.c")
            .file("external/7zip/C/Lzma2Enc.c")
            .file("external/7zip/C/LzFind.c")
            .file("benches/ffi/lzma2_enc.c")
            .compile("jz_7zip_lzma2_enc");
        // xz 5.6.x (liblzma): the raw LZMA2 coder subset as the xz
        // competitor leg. Each vendored .c its own translation unit; the
        // HAVE_* set is what the CMake build propagates to compile the
        // same codec subset.
        let xz = || {
            let mut b = cc::Build::new();
            b.include("external/xz/src/liblzma")
                .include("external/xz/src/liblzma/api")
                .include("external/xz/src/liblzma/common")
                .include("external/xz/src/liblzma/lzma")
                .include("external/xz/src/liblzma/lz")
                .include("external/xz/src/liblzma/rangecoder")
                .include("external/xz/src/liblzma/simple")
                .include("external/xz/src/liblzma/delta")
                .include("external/xz/src/common")
                .include("external/xz/src/liblzma/check")
                .define("HAVE_ENCODERS", None)
                .define("HAVE_DECODERS", None)
                .define("HAVE_ENCODER_LZMA1", None)
                .define("HAVE_ENCODER_LZMA2", None)
                .define("HAVE_DECODER_LZMA1", None)
                .define("HAVE_DECODER_LZMA2", None)
                // preset 5/6 ride the BT4 match finder; without the MF
                // define lz_encoder_prepare rejects the chain.
                .define("HAVE_MF_BT4", None)
                // sysdefs.h's config substitutes (the tuklib/autotools
                // check results a liblzma build propagates): LP64 size_t,
                // C99 stdbool.
                .define("SIZEOF_SIZE_T", Some("8"))
                .define("HAVE_STDBOOL_H", None)
                .define("HAVE__BOOL", Some("1"))
                .opt_level(2)
                .warnings(false);
            for f in [
                "common/common.c",
                "common/filter_common.c",
                "common/filter_encoder.c",
                "common/filter_decoder.c",
                "common/filter_buffer_encoder.c",
                "common/filter_buffer_decoder.c",
                "common/vli_size.c",
                "lzma/fastpos_table.c",
                "lzma/lzma_encoder_presets.c",
                "lzma/lzma_encoder.c",
                "lzma/lzma_encoder_optimum_fast.c",
                "lzma/lzma_encoder_optimum_normal.c",
                "lzma/lzma_decoder.c",
                "lzma/lzma2_encoder.c",
                "lzma/lzma2_decoder.c",
                "lz/lz_decoder.c",
                "lz/lz_encoder.c",
                "lz/lz_encoder_mf.c",
                "check/crc32_table.c",
                "rangecoder/price_table.c",
            ] {
                b.file(format!("external/xz/src/liblzma/{}", f));
            }
            b.file("benches/ffi/xz_lzma.c");
            b
        };
        xz().compile("jz_xz_lzma2");
    }
}

fn install_git_hooks() {
    let git = std::path::Path::new(".git");
    if !git.is_dir() {
        return; // missing or a file (git worktree)
    }
    install_hook("scripts/pre-commit", ".git/hooks/pre-commit");
    install_hook("scripts/pre-push", ".git/hooks/pre-push");
}

fn install_hook(src: &str, dst: &str) {
    let src = std::path::Path::new(src);
    let dst = std::path::Path::new(dst);

    if !src.exists() {
        return;
    }

    let needs_update = !dst.exists() || {
        let src_mtime = src.metadata().and_then(|m| m.modified()).ok();
        let dst_mtime = dst.metadata().and_then(|m| m.modified()).ok();
        src_mtime > dst_mtime
    };

    if needs_update {
        let content = std::fs::read(src).unwrap_or_else(|_| panic!("read {}", src.display()));
        std::fs::write(dst, &content).unwrap_or_else(|_| panic!("write {}", dst.display()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dst, std::fs::Permissions::from_mode(0o755))
                .unwrap_or_else(|_| panic!("chmod +x {}", dst.display()));
        }
    }
}
