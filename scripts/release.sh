#!/bin/sh
# Builds the programs people download, for Mac and Linux, on a Mac:
#   scripts/release.sh           builds them into dist/, and nothing leaves this computer
#   scripts/release.sh --draft   and puts them on GitHub as a draft release, which nobody sees until a person publishes it
# It needs the four targets below (`rustup target add`) and python3.
set -eu
cd "$(dirname "$0")/.."
TARGETS="aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-musl x86_64-unknown-linux-musl"
REPO=overfocus/agent-neuron-workshop
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
commit=$(git rev-parse HEAD)

if [ "${1:-}" = --draft ]; then
    [ -z "$(git status --porcelain)" ] || { echo "there are changes that are not committed" >&2; exit 1; }
    git fetch -q origin main
    [ "$commit" = "$(git rev-parse origin/main)" ] || { echo "this is not what main is on GitHub" >&2; exit 1; }
    ! gh release view "v$version" -R "$REPO" >/dev/null 2>&1 || { echo "v$version is there already: raise the version in Cargo.toml" >&2; exit 1; }
fi

# Rust writes the paths of its sources into a program, and those would name the person who built it.
export RUSTFLAGS="--remap-path-prefix=$PWD=workshop --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=rustup"
export MACOSX_DEPLOYMENT_TARGET=11.0
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld

mkdir -p dist
rm -f dist/neuron-workshop-*.tar.gz dist/SHA256SUMS dist/install.sh
python3 scripts/licenses.py >dist/LICENSES.txt
for t in $TARGETS; do
    echo "$t"
    cargo build -q --release --locked --bin neuron-workshop --target "$t"
    out=dist/$t
    mkdir -p "$out"
    cp "target/$t/release/neuron-workshop" LICENSE dist/LICENSES.txt "$out/"
    if grep -qaF "$HOME" "$out/neuron-workshop" "$out/LICENSES.txt"; then
        echo "$out names the home folder of whoever built it" >&2
        exit 1
    fi
    COPYFILE_DISABLE=1 tar --uid 0 --gid 0 --uname '' --gname '' -czf "dist/neuron-workshop-$t.tar.gz" -C "$out" neuron-workshop LICENSE LICENSES.txt
done
cp scripts/install.sh dist/install.sh
(cd dist && shasum -a 256 neuron-workshop-*.tar.gz >SHA256SUMS && cat SHA256SUMS)

if [ "${1:-}" = --draft ]; then
    gh release create "v$version" -R "$REPO" --draft --target "$commit" --title "v$version" --generate-notes dist/neuron-workshop-*.tar.gz dist/SHA256SUMS dist/install.sh
    echo "A draft. Nobody sees it until you publish it."
fi
