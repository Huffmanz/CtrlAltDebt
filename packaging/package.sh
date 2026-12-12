#!/bin/sh
# Builds the shareable Apple silicon and x64 Windows archives in target/dist.
# Run on an Apple silicon Mac with LLVM_MINGW set to an extracted llvm-mingw
# release (https://github.com/mstorsjo/llvm-mingw).
set -eu
cd "$(dirname "$0")/.."
: "${LLVM_MINGW:?Set LLVM_MINGW to an llvm-mingw directory to build for Windows}"
root=$PWD
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
: "${version:?No package version in Cargo.toml}"
commit=$(git rev-parse --short HEAD)
[ -z "$(git status --porcelain -- src catalog Cargo.toml Cargo.lock packaging)" ] || commit="$commit-dirty"
name="CtrlAltDebt-$version"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
dist=target/dist
rm -rf "$dist"
mkdir -p "$dist"
fill() {
    sed -e "s/@VERSION@/$version/" -e "s/@COMMIT@/$commit/" "packaging/$1" > "$2/$1"
}

cargo build --release --locked --target aarch64-apple-darwin --bin ctrl-alt-debt
mac="$work/$name-macos-arm64"
app="$mac/Ctrl Alt Debt.app"
mkdir -p "$app/Contents/MacOS"
cp target/aarch64-apple-darwin/release/ctrl-alt-debt "$app/Contents/MacOS/"
fill Info.plist "$app/Contents"
plutil -lint "$app/Contents/Info.plist" > /dev/null
# Apple silicon refuses unsigned code, so seal the bundle with an ad-hoc signature.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
# Capture first so a failed inspection stops the script.
links=$(otool -L "$app/Contents/MacOS/ctrl-alt-debt")
if printf '%s\n' "$links" | tail -n +2 | grep -v -e '^[[:space:]]*/usr/lib/' -e '^[[:space:]]*/System/Library/'; then
    echo "The Mac build links a library outside the OS" >&2
    exit 1
fi
fill README.txt "$mac"
ditto -c -k --keepParent "$mac" "$dist/$(basename "$mac").zip"

# Link libunwind statically. A clean Windows PC has no llvm-mingw DLLs.
CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$LLVM_MINGW/bin/x86_64-w64-mingw32-clang" \
CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-C target-feature=+crt-static" \
    cargo build --release --locked --target x86_64-pc-windows-gnullvm --bin ctrl-alt-debt
win="$work/$name-windows-x64"
mkdir -p "$win"
cp target/x86_64-pc-windows-gnullvm/release/ctrl-alt-debt.exe "$win/Ctrl Alt Debt.exe"
imports=$("$LLVM_MINGW/bin/llvm-objdump" -p "$win/Ctrl Alt Debt.exe")
# Every import must ship with Windows 10.
if printf '%s\n' "$imports" | sed -n 's/^[[:space:]]*DLL Name: //p' | grep -v -i -x \
    -e 'api-ms-win-[a-z0-9-]*\.dll' -e kernel32.dll -e user32.dll -e gdi32.dll -e opengl32.dll \
    -e ole32.dll -e imm32.dll -e uxtheme.dll -e shell32.dll -e dwmapi.dll -e shlwapi.dll \
    -e advapi32.dll -e ntdll.dll -e bcryptprimitives.dll; then
    echo "The Windows build needs a runtime DLL that Windows does not ship" >&2
    exit 1
fi
fill README.txt "$win"
(cd "$work" && zip -q -r -X "$root/$dist/$(basename "$win").zip" "$(basename "$win")")

(cd "$dist" && shasum -a 256 ./*.zip > SHA256SUMS)
cat "$dist/SHA256SUMS"
