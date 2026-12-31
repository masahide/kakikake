#!/bin/sh
# Kakikake preview, v0.1.0-preview.1. Run in a fresh sh, never source this file.
# The installer and uninstaller use the same destination and receipt checks.
set -eu
umask 077
unset CDPATH ENV BASH_ENV TAR_OPTIONS GZIP COPYFILE_DISABLE
export LC_ALL=C

version=v0.1.0-preview.1
notice=THIRD-PARTY-NOTICES.txt
notice_sha=e340d09a864c433bd5b5765e33a951b761543cbb05d87934eab601bdbc8b8f89
guide_sha=691b03f4a98f7a70a6c4755293f29d255993bfe81e1b024c9bba0b0e032d770c
receipt=.kakikake-preview
fail() { printf 'Kakikake: %s\n' "$*" >&2; exit 1; }
exists() { [ -e "$1" ] || [ -L "$1" ]; }

platform() {
    user_id=$(id -u)
    [ "$user_id" != 0 ] || fail 'Use a regular user account, without sudo.'
    system=$(uname -s)
    case "$system/$(uname -m)" in
        Linux/x86_64)
            asset=kakikake-$version-ubuntu-x86_64.tar.gz
            archive_sha=b493e17b6f7e42219d929445455bbac93f366b0dfe176f083fef8e10afc119e0
            binary_sha=234d7da3da26cb913d423b74b67bc59ade3d21142496ba6d52935e920f2667e4
            ;;
        Darwin/arm64)
            asset=kakikake-$version-macos-arm64.tar.gz
            archive_sha=9d8aac56dbe48f80f16a74256316d3b848810d32dbcf2aef925e3cb031d1d9c4
            binary_sha=7831090f051d2ce5c110d1949fe3af61ec8d7e40555a7f4dd6c7ada6236198bc
            ;;
        *) fail 'Supported targets: Ubuntu x86_64 and macOS arm64 (native terminal).' ;;
    esac
}

digest() {
    if [ "$system" = Darwin ]; then
        line=$(shasum -a 256) || return 1
    else
        line=$(sha256sum) || return 1
    fi
    printf '%s\n' "${line%% *}"
}

# Owner, mode, link count and inode. No symlinks are followed.
metadata() {
    if [ "$system" = Darwin ]; then
        stat -f '%u:%Lp:%l:%i' "$1"
    else
        stat -c '%u:%a:%h:%i' "$1"
    fi
}

check_parent() {
    [ -d "$1" ] && [ ! -L "$1" ] && [ -x "$1" ] &&
        [ "$(cd -P "$1" && pwd -P)" = "$1" ] ||
        fail 'Use an existing local parent directory without links, . or ..'
    info=$(metadata "$1") || fail 'Cannot inspect the parent directory.'
    case "$info" in
        "$user_id":[0-7][0145][0145]:*) ;;
        *) fail 'Choose a parent you own that others cannot write to.' ;;
    esac
    if [ "$system" = Linux ]; then
        fs=$(stat -f -c %T "$1") || fail 'Cannot identify filesystem.'
        case "$fs" in 9p|v9fs|drvfs|cifs|smb*|nfs*|fuseblk) fail 'Use local Linux storage.' ;; esac
    fi
}

# Use filesystem identities as well as names. On a Mac, different case or
# different Unicode compositions may identify the very same directory.
contains_directory() {
    [ -d "$1" ] || return 1
    ancestor=$2
    while [ -n "$ancestor" ]; do
        if [ "$1" -ef "$ancestor" ]; then return 0; fi
        ancestor=${ancestor%/*}
    done
    return 1
}

# The ledger may be named with repeated separators, dot components, or an
# alias of an existing directory. Check the existing part even when the
# configured data folder itself has not been created yet.
reject_overlap() {
    data=$1/
    case "$target" in "$data"*) fail 'Use a location outside Kakikake data storage.' ;; esac
    case "$data" in "$target"*) fail 'The selected directory would contain Kakikake data.' ;; esac
    if contains_directory "$1" "$dest" || contains_directory "$dest" "$1"; then
        fail 'Installation and data directories overlap.'
    fi
}

check_storage() {
    case "$1" in
        *[[:cntrl:]]*|*/..|*/../*) fail 'Cannot verify the data directory.' ;;
        /*) ;;
        *) fail 'Use an absolute data directory.' ;;
    esac
    probe=$(printf '%s\n' "$1" | awk -F/ '{
        for (i = 2; i <= NF; i++) if ($i != "" && $i != ".") printf "/%s", $i
    }') || fail 'Cannot normalize the data directory.'
    reject_overlap "$probe"
    suffix=
    while [ -n "$probe" ] && [ ! -d "$probe" ]; do
        if exists "$probe"; then fail 'Cannot verify the data directory.'; fi
        suffix=/${probe##*/}$suffix
        probe=${probe%/*}
    done
    real=$(cd -P "${probe:-/}" && pwd -P) || fail 'Cannot inspect the data directory.'
    reject_overlap "${real%/}$suffix"
    # For two as-yet missing names, let the destination filesystem compare
    # their first components inside the private staging directory.
    if [ -n "$2" ] && [ -n "$suffix" ] && [ "$real" -ef "$parent" ]; then
        part=${suffix#/}
        if [ "$2/${part%%/*}" -ef "$2/$leaf" ]; then
            fail 'The selected directory would contain Kakikake data.'
        fi
    fi
}

check_data_locations() {
    if [ -n "${KAKIKAKE_HOME:-}" ]; then check_storage "$KAKIKAKE_HOME" "$1"; fi
    if [ -n "${HOME:-}" ]; then check_storage "$HOME/.local/share/kakikake" "$1"; fi
}

locate() {
    custom=0
    if [ "${KAKIKAKE_INSTALL_DIR+x}" = x ]; then
        custom=1
        dest=$KAKIKAKE_INSTALL_DIR
    else
        [ -n "${HOME:-}" ] || fail 'HOME is missing.'
        dest=$HOME/.kakikake-preview/$version
    fi
    case "$dest" in /*) ;; *) fail 'Use an absolute installation path.' ;; esac
    case "$dest" in
        */|*/.|*/..|*/./*|*/../*|*//*|*[[:cntrl:]]*) fail 'Invalid installation path.' ;;
    esac
    # Reject a mistaken destination in the active ledger or the default one.
    target=$dest/
    case "$(printf '%s' "$target" | tr '[:upper:]' '[:lower:]')" in
        */vaults-v1/*|*/.kakikake-removing-*|*/.kakikake-install-*)
            fail 'Use a location outside management and staging directories.' ;;
    esac
    parent=${dest%/*}
    leaf=${dest##*/}
    [ "${#leaf}" -le 220 ] || fail 'Choose a shorter installation folder name.'
    check_data_locations ''
    [ -n "$parent" ] || fail 'Choose a private subdirectory.'
    if [ "$custom" = 0 ]; then check_parent "$HOME"; fi
    if ! exists "$parent"; then
        if [ "$operation" = remove ] && [ "$custom" = 0 ]; then
            printf 'No Kakikake preview directory. Nothing removed.\n'
            exit 0
        fi
        [ "$custom" = 0 ] || fail 'The custom parent must already exist.'
        mkdir "$parent" || fail 'Cannot create the preview directory.'
    fi
    check_parent "$parent"
    path_id=$(printf '%s\n' "$dest" | digest) || fail 'Cannot identify destination.'
    [ "${#path_id}" = 64 ] || fail 'Cannot identify destination.'
    # Name the recovery directory on the same filesystem, so all aliases
    # resolve it even when the original directory has already been moved.
    pending=$parent/.kakikake-removing-$leaf
    if exists "$pending"; then
        fail "Unfinished removal. Inspect the remaining files at $pending"
    fi
}

file_matches() {
    [ ! -L "$1" ] && [ -f "$1" ] || return 1
    info=$(metadata "$1") || return 1
    case "$info" in "$user_id:$2:1:"*) ;; *) return 1 ;; esac
    actual=$(digest < "$1") || return 1
    [ "$actual" = "$3" ]
}

# A moved or manually extracted copy is not this installation.
make_receipt() {
    directory=$(metadata "$1") || return 1
    binary=$(metadata "$1/kakikake") || return 1
    guide=$(metadata "$1/README-ja.md") || return 1
    licenses=$(metadata "$1/$notice") || return 1
    marker=$(metadata "$1/$receipt") || return 1
    printf 'Kakikake %s\n%s\n%s\n%s\n%s\n%s\n%s\n%s\n' \
        "$version" "$archive_sha" "$path_id" "$directory" "$binary" "$guide" "$licenses" "$marker"
}

matches() {
    [ ! -L "$1" ] && [ -d "$1" ] || return 1
    info=$(metadata "$1") || return 1
    case "$info" in "$user_id:700:"*) ;; *) return 1 ;; esac
    for entry in "$1"/* "$1"/.[!.]* "$1"/..?*; do
        exists "$entry" || continue
        case "${entry##*/}" in kakikake|README-ja.md|"$notice"|"$receipt") ;; *) return 1 ;; esac
    done
    file_matches "$1/kakikake" 700 "$binary_sha" || return 1
    file_matches "$1/README-ja.md" 600 "$guide_sha" || return 1
    file_matches "$1/$notice" 600 "$notice_sha" || return 1
    expected=$(make_receipt "$1") || return 1
    expected_sha=$(printf '%s\n' "$expected" | digest) || return 1
    file_matches "$1/$receipt" 600 "$expected_sha"
}

check_runtime() {
    if [ "$system" = Linux ]; then
        runtime=$(getconf GNU_LIBC_VERSION 2>/dev/null) || fail 'glibc 2.39 or newer required.'
        case "$runtime" in 'glibc 2.'*) ;; *) fail 'glibc 2.39 or newer required.' ;; esac
        minor=${runtime#glibc 2.}
        [ "${minor%%.*}" -ge 39 ] || fail 'glibc 2.39 or newer required.'
    else
        os_version=$(sw_vers -productVersion)
        [ "${os_version%%.*}" -ge 11 ] || fail 'macOS 11 or newer required.'
    fi
}

cleanup() {
    # Only files in this invocation's private staging area. No recursive deletion.
    if [ -d "$stage" ] && [ ! -L "$stage" ]; then
        if [ -d "$payload" ] && [ ! -L "$payload" ]; then
            rm -f "$payload/$receipt" "$payload/$notice" "$payload/README-ja.md" "$payload/kakikake"
            rmdir "$payload" || printf 'Staging files remain in %s\n' "$stage" >&2
        fi
        rm -f "$stage/$asset"
        rmdir "$stage" || printf 'Staging directory remains at %s\n' "$stage" >&2
    fi
}

install_preview() {
    operation=install
    platform
    check_runtime
    locate
    if exists "$dest"; then
        matches "$dest" || fail "Existing, changed or unknown installation. Nothing overwritten at $dest"
        printf 'Kakikake %s (M3) already installed at %s\n' "$version" "$dest"
        return
    fi
    stage=$(mktemp -d "$parent/.kakikake-install.XXXXXXXX") || fail 'Cannot create staging area.'
    payload=$stage/$leaf
    trap cleanup EXIT
    trap 'exit 1' HUP INT TERM
    [ "$leaf" != "$asset" ] || fail 'Choose a directory name, not the archive name.'
    if [ "${KAKIKAKE_INSTALL_ARCHIVE+x}" = x ]; then
        case "$KAKIKAKE_INSTALL_ARCHIVE" in /*) ;; *) fail 'Use an absolute archive path.' ;; esac
        [ -f "$KAKIKAKE_INSTALL_ARCHIVE" ] && [ ! -L "$KAKIKAKE_INSTALL_ARCHIVE" ] ||
            fail 'Choose a regular archive file.'
        cat "$KAKIKAKE_INSTALL_ARCHIVE" > "$stage/$asset"
    else
        url=https://github.com/masahide/kakikake/releases/download/$version/$asset
        curl -q --proto '=https' --proto-redir '=https' -fsSL --connect-timeout 20 \
            --max-time 180 --max-filesize 7000000 -o "$stage/$asset" "$url" ||
            fail 'Download failed. Nothing installed.'
    fi
    actual=$(digest < "$stage/$asset") || fail 'Cannot read the downloaded archive.'
    [ "$actual" = "$archive_sha" ] || fail 'Archive SHA-256 mismatch. Nothing installed.'
    mkdir "$payload"
    check_data_locations "$stage"
    tar -xzf "$stage/$asset" -C "$payload" kakikake README-ja.md "$notice" || fail 'Cannot extract archive.'
    chmod 700 "$payload/kakikake"
    chmod 600 "$payload/README-ja.md" "$payload/$notice"
    make_receipt "$payload" > "$payload/$receipt"
    matches "$payload" || fail 'Extracted files do not match the preview.'
    if exists "$dest"; then fail 'A destination appeared. Nothing overwritten.'; fi
    # Same filesystem and same basename. -n never replaces an existing target.
    mv -n "$payload" "$parent/" || fail 'Cannot publish the installation.'
    if exists "$payload"; then fail 'Destination already exists. Nothing overwritten.'; fi
    matches "$dest" || fail "Cannot verify the installed files. Do not run them. Inspect $dest"
    printf 'Installed Kakikake %s (M3) at %s\n' "$version" "$dest"
    printf 'No watcher or sync started. See %s/README-ja.md\n' "$dest"
}

# Keep the call last so a partial transfer cannot start the installation.
install_preview
