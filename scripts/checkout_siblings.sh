#!/usr/bin/env bash
# checkout_siblings.sh — clone path-dep sibling crates beside this checkout.
# xzippy currently depends on lazippy (pure-Rust LZMA, decode engine).
set -euo pipefail

for name in lazippy; do
  dest="../${name}"
  if [ -d "${dest}" ]; then
    echo "  [skip] ${dest} already exists"
    continue
  fi
  echo "  [clone] JackDanger/${name} -> ${dest}"
  tmp="_sibling_${name}"
  git clone --depth=1 "https://github.com/JackDanger/${name}.git" "${tmp}"
  mkdir -p "${dest}"
  cp -r "${tmp}/." "${dest}/"
  rm -rf "${dest}/.git" "${tmp}"
done

echo "Sibling crates ready."
