#!/bin/sh
# Builds the shareable Apple silicon and x64 Windows archives in target/dist.
# Run on an Apple silicon Mac with LLVM_MINGW set to an extracted llvm-mingw
# release (https://github.com/mstorsjo/llvm-mingw).
set -eu
cd "$(dirname "$0")/.."
: "${LLVM_MINGW:?Set LLVM_MINGW to an llvm-mingw directory to build for Windows}"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
commit=$(git rev-parse --short HEAD)
[ -z "$(git status --porcelain -- src catalog Cargo.toml Cargo.lock packaging)" ] || commit="$commit-dirty"
name="CtrlAltDebt-$version"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
dist=target/dist
rm -rf "$dist"
mkdir -p "$dist"
readme() {
    sed -e "s/@VERSION@/$version/" -e "s/@COMMIT@/$commit/" packaging/README.txt > "$1/README.txt"
}

cargo build --release --locked --target aarch64-apple-darwin
mac="$work/$name-macos-arm64"
app="$mac/Ctrl Alt Debt.app"
mkdir -p "$app/Contents/MacOS"
cp target/aarch64-apple-darwin/release/ctrl-alt-debt "$app/Contents/MacOS/"
sed "s/@VERSION@/$version/" packaging/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" > /dev/null
# Apple silicon refuses unsigned code, so seal the bundle with an ad-hoc signature.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
if otool -L "$app/Contents/MacOS/ctrl-alt-debt" | tail -n +2 | grep -v -e '/usr/lib/' -e '/System/Library/'; then
    echo "The Mac build links a library outside the OS" >&2
    exit 1
fi
readme "$mac"
ditto -c -k --keepParent "$mac" "$dist/$name-macos-arm64.zip"

# Link libunwind statically. A clean Windows PC has no llvm-mingw DLLs.
CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$LLVM_MINGW/bin/x86_64-w64-mingw32-clang" \
CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-C target-feature=+crt-static" \
    cargo build --release --locked --target x86_64-pc-windows-gnullvm --bin ctrl-alt-debt
win="$work/$name-windows-x64"
mkdir -p "$win"
cp target/x86_64-pc-windows-gnullvm/release/ctrl-alt-debt.exe "$win/Ctrl Alt Debt.exe"
if "$LLVM_MINGW/bin/llvm-objdump" -p "$win/Ctrl Alt Debt.exe" | grep -i 'DLL Name' |
    grep -i -e libunwind -e 'libc++' -e libgcc -e libwinpthread -e vcruntime; then
    echo "The Windows build needs a runtime DLL that Windows does not ship" >&2
    exit 1
fi
readme "$win"
(cd "$work" && zip -q -r -X "$OLDPWD/$dist/$name-windows-x64.zip" "$name-windows-x64")

(cd "$dist" && shasum -a 256 ./*.zip > SHA256SUMS)
cat "$dist/SHA256SUMS"
