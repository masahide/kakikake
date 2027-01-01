#!/bin/sh
# Install or update the verified Kakikake executable. Rendered once per release.
set -eu
umask 077
fail() { printf 'Kakikake: %s\n' "$*" >&2; exit 1; }

version=@VERSION@
case "$version" in v*) ;; *) fail 'Use install.sh from a published Kakikake release.' ;; esac
case "$HOME" in /*) ;; *) fail 'HOME must be an absolute path.' ;; esac
user_id=$(id -u)
[ "$user_id" != 0 ] || fail 'Run as a regular user without sudo.'
case "$(uname -s)/$(uname -m)" in
    Linux/x86_64)
        url=@LINUX_URL@
        archive_sha=@LINUX_ARCHIVE@
        binary_sha=@LINUX_BINARY@
        digest() { sha256sum; }
        owner_links() { stat -c '%u:%h' "$1"; }
        runtime=$(getconf GNU_LIBC_VERSION 2>/dev/null) || fail 'glibc 2.39 or newer required.'
        case "$runtime" in 'glibc 2.'*) ;; *) fail 'glibc 2.39 or newer required.' ;; esac
        minor=${runtime#glibc 2.}
        [ "${minor%%.*}" -ge 39 ] || fail 'glibc 2.39 or newer required.'
        ;;
    Darwin/arm64)
        url=@MACOS_URL@
        archive_sha=@MACOS_ARCHIVE@
        binary_sha=@MACOS_BINARY@
        digest() { shasum -a 256; }
        owner_links() { stat -f '%u:%l' "$1"; }
        ;;
    *) fail 'Supported targets: Ubuntu x86_64 and macOS arm64 (native terminal).' ;;
esac

matches() {
    hash=$(digest < "$1") || return 1
    [ "${hash%% *}" = "$2" ]
}

bin=$HOME/.local/bin
dest=$bin/kakikake
show_path() {
    if [ "$(command -v kakikake || :)" != "$dest" ]; then
        printf '%s\n' 'Add this line to your shell profile once:' '  export PATH="$HOME/.local/bin:$PATH"' \
            'Run now: "$HOME/.local/bin/kakikake" setup'
    fi
}

for part in "$HOME" "$HOME/.local" "$bin" "$dest"; do
    [ ! -L "$part" ] || fail "A link is not a valid installation path: $part"
done
if [ -e "$dest" ]; then
    [ -f "$dest" ] && [ "$(owner_links "$dest")" = "$user_id:1" ] ||
        fail "Expected an unlinked file owned by the current user: $dest"
    if matches "$dest" "$binary_sha"; then
        [ -x "$dest" ] || fail "Not executable: $dest"
        printf 'Already installed: kakikake %s (%s)\n' "$version" "$dest"
        show_path
        exit 0
    fi
fi

# A private download directory. The installer stages the replacement next to
# the destination and performs the final rename only after verification.
work=$(mktemp -d "$HOME/.kakikake-install.XXXXXXXX") || fail 'Cannot create a temporary directory.'
cleanup() {
    rm -f "$work/release.tar.gz" "$work/kakikake"
    rmdir "$work"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
curl -q --proto '=https' --proto-redir '=https' -fsSL --connect-timeout 20 \
    --max-time 120 --max-filesize 7000000 -o "$work/release.tar.gz" "$url"
matches "$work/release.tar.gz" "$archive_sha" || fail 'Archive checksum mismatch.'
tar -xOzf "$work/release.tar.gz" kakikake > "$work/kakikake"
matches "$work/kakikake" "$binary_sha" || fail 'Executable checksum mismatch.'
chmod 700 "$work/kakikake"
"$work/kakikake" self-install --sha256 "$binary_sha"
show_path
