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
