#!/bin/sh
# Run in a fresh sh, never source this file.
# The installer and uninstaller use the same destination and receipt checks.
set -eu
umask 077
unset CDPATH ENV BASH_ENV TAR_OPTIONS GZIP COPYFILE_DISABLE
export LC_ALL=C

version=v0.1.0-preview.1
notice=THIRD-PARTY-NOTICES.txt
notice_sha=e340d09a864c433bd5b5765e33a951b761543cbb05d87934eab601bdbc8b8f89
guide_sha=691b03f4a98f7a70a6c4755293f29d255993bfe81e1b024c9bba0b0e032d770c
# The unfilled preview template predates the English guide.
guide_en_sha=
receipt=.kakikake-preview
fail() { printf 'Kakikake: %s\n' "$*" >&2; exit 1; }
exists() { [ -e "$1" ] || [ -L "$1" ]; }

# Only trust release metadata packaged with these scripts.
select_release() {
    [ "$1" != "$version" ] || return 0
    while read -r release win notices ja en linux_tar linux_exe mac_tar mac_exe; do
        [ "$release" = "$1" ] || continue
        version=$release
        notice_sha=$notices
        guide_sha=$ja
        guide_en_sha=$en
        if [ "$en" = - ]; then guide_en_sha=; fi
        if [ "$system" = Darwin ]; then
            archive_sha=$mac_tar
            binary_sha=$mac_exe
        else
            archive_sha=$linux_tar
            binary_sha=$linux_exe
        fi
        return 0
    done <<'RELEASES'
# Previous release hashes
RELEASES
    fail 'Unsupported Kakikake release.'
}

active_release() {
    link=$(readlink "$parent/bin/kakikake") || fail 'Missing Kakikake command link.'
    case "$link" in
        ../v*/kakikake) link=${link#../}; printf '%s\n' "${link%/kakikake}" ;;
        *) fail 'Unknown Kakikake command link.' ;;
    esac
}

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
    if [ -n "${HOME:-}" ]; then
        standard=$HOME/.kakikake-preview/$version
        if [ "$dest" = "$standard" ]; then
            custom=0
        elif [ "$dest" -ef "$standard" ] ||
            { [ "$system" = Darwin ] && [ "${dest%/*}" -ef "${standard%/*}" ] &&
              [ "$(printf '%s' "${dest##*/}" | tr '[:upper:]' '[:lower:]')" = "$version" ]; }; then
            fail 'Use the standard preview path, not an alias.'
        fi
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
    if [ -n "$guide_en_sha" ]; then
        guide_en=$(metadata "$1/README.md") || return 1
    fi
    printf 'Kakikake %s\n' "$version"
    printf '%s\n' "$archive_sha" "$path_id" "$directory" "$binary" "$guide" \
        ${guide_en_sha:+"$guide_en"} "$licenses" "$marker"
}

matches() {
    [ ! -L "$1" ] && [ -d "$1" ] || return 1
    info=$(metadata "$1") || return 1
    case "$info" in "$user_id:700:"*) ;; *) return 1 ;; esac
    for entry in "$1"/* "$1"/.[!.]* "$1"/..?*; do
        exists "$entry" || continue
        case "${entry##*/}" in
            kakikake|README-ja.md|"$notice"|"$receipt") ;;
            README.md) [ -n "$guide_en_sha" ] || return 1 ;;
            *) return 1 ;;
        esac
    done
    file_matches "$1/kakikake" 700 "$binary_sha" || return 1
    file_matches "$1/README-ja.md" 600 "$guide_sha" || return 1
    if [ -n "$guide_en_sha" ]; then
        file_matches "$1/README.md" 600 "$guide_en_sha" || return 1
    fi
    file_matches "$1/$notice" 600 "$notice_sha" || return 1
    expected=$(make_receipt "$1") || return 1
    expected_sha=$(printf '%s\n' "$expected" | digest) || return 1
    file_matches "$1/$receipt" 600 "$expected_sha"
}

# Only the standard preview gets a command. Do not execute shell startup
# files or infer ownership from the text of a user's PATH.
path_env() {
    cat <<'ENV'
case ":${PATH-}:" in
    *:"$HOME/.kakikake-preview/bin":*) ;;
    *) export PATH="${PATH:+$PATH:}$HOME/.kakikake-preview/bin" ;;
esac
ENV
}

# The command receipt records the PATH entries managed by Kakikake.
path_receipt() {
    printf '%s\n%s\n' "$login" "$kinds"
    printf '%s\n' "$path_id" "$login" "$kinds" | digest
    metadata "$1/bin"
    metadata "$1/bin/kakikake"
    metadata "$1/env"
    metadata "$1/.kakikake-path"
}

verify_path() {
    [ -d "$parent/bin" ] && [ ! -L "$parent/bin" ] &&
        [ -L "$parent/bin/kakikake" ] &&
        [ "$(readlink "$parent/bin/kakikake")" = "../$version/kakikake" ] &&
        file_matches "$parent/env" 600 "$(path_env | digest)" &&
        file_matches "$record" 600 "$(path_receipt "$parent" | digest)" ||
        fail 'Unknown or changed command, env or PATH receipt. Check the preview directory.'
}

# Check planned PATH files too, including a data folder that does not yet
# exist. Use a private empty comparison file for case-insensitive filesystems.
check_path_location() (
    dest=$1
    target=$dest/
    parent=${dest%/*}
    leaf=${dest##*/}
    : > "$work/check/$leaf"
    check_data_locations "$work/check"
)

profile_info() {
    [ -f "$1" ] && [ ! -L "$1" ] && [ -w "$1" ] || return 1
    profile_meta=$(metadata "$1") || return 1
    case "$profile_meta" in "$user_id":[67][0145][0145]:1:*) ;; *) return 1 ;; esac
    printf '%s\n' "$profile_meta"
}

# Never read an edited profile as shell code. Record byte offsets, not a
# rewritten version of the user's lines. An absent final LF matters too.
prepare_profile() {
    profile=$HOME/$name
    check_path_location "$profile"
    if ! exists "$profile"; then
        [ "$managed" = 0 ] || fail "Missing startup file: $name"
        kind=C
        printf '%s\n' "$hook" > "$work/$name"
        return
    fi
    profile_info "$profile" > "$work/$name.stat" || fail "Unsafe or unwritable startup file: $name"
    cp -p "$profile" "$work/$name"
    tr -d '\000' < "$work/$name" > "$work/$name.orig"
    cmp -s "$work/$name.orig" "$profile" || fail "Binary or changing startup file: $name"
    offset=$(HOOK="$hook" awk '
        index($0, "# Kakikake PATH") {
            if ($0 != ENVIRON["HOOK"] || found++) exit 1
            printf "%.0f\n", pos + 0
        }
        { pos += length($0) + 1 }
    ' "$work/$name.orig") || fail "Changed or duplicate PATH line in $name"
    if [ "$managed" = 0 ]; then
        [ -z "$offset" ] || fail "Unowned PATH line in $name"
        kind=E
        if [ -n "$(tail -c 1 "$work/$name.orig")" ]; then
            kind=J
            printf '\n' >> "$work/$name"
        fi
        printf '%s\n' "$hook" >> "$work/$name"
        return
    fi
    [ -n "$offset" ] || fail "Missing PATH line in $name"
    end=$((offset + ${#hook} + 1))
    size=$(wc -c < "$work/$name.orig")
    [ "$end" -le "$size" ] || fail "Incomplete PATH line in $name"
    # If text was appended afterwards, keep the needed line separator.
    if [ "$kind" = J ] && [ "$offset" -gt 0 ] && [ "$end" -eq "$size" ]; then
        offset=$((offset - 1))
    fi
    {
        # BSD head rejects -c 0 when our line starts the file.
        if [ "$offset" -gt 0 ]; then head -c "$offset" "$work/$name.orig"; fi
        if [ "$end" -lt "$size" ]; then tail -c "+$((end + 1))" "$work/$name.orig"; fi
    } > "$work/$name"
}

profile_unchanged() {
    if [ -f "$work/$name.stat" ]; then
        info=$(profile_info "$HOME/$name") &&
            [ "$info" = "$(cat "$work/$name.stat")" ] &&
            cmp -s "$HOME/$name" "$work/$name.orig" && return
    elif ! exists "$HOME/$name"; then
        return
    fi
    fail "Startup file changed during setup: $name"
}

apply_profiles() {
    remaining=$kinds
    for name in $profiles; do
        profile_unchanged
        if [ ! -f "$work/$name.stat" ]; then
            mv -n "$work/$name" "$HOME/"
            if exists "$work/$name"; then fail "Startup file appeared: $name"; fi
        elif [ "${remaining%"${remaining#?}"}" = C ] && [ ! -s "$work/$name" ]; then
            rm "$HOME/$name"
        else
            mv -f "$work/$name" "$HOME/$name"
        fi
        remaining=${remaining#?}
    done
}

cleanup_path() {
    [ -n "${work:-}" ] && [ -d "$work" ] && [ ! -L "$work" ] || return 0
    for name in ${profiles:-}; do
        rm -f "$work/$name" "$work/$name.orig" "$work/$name.stat"
    done
    if [ -d "$work/check" ] && [ ! -L "$work/check" ]; then
        for name in bin env .kakikake-path .kakikake-path-changing ${profiles:-}; do
            rm -f "$work/check/$name"
        done
        rmdir "$work/check"
    fi
    rmdir "$work" || printf 'Inspect PATH staging directory: %s\n' "$work" >&2
}

prepare_path() {
    managed=0
    work=
    profiles=
    [ "$custom" = 0 ] || return 0
    case "$HOME" in *:*) fail 'HOME cannot contain the PATH separator.' ;; esac
    record=$parent/.kakikake-path
    changing=$parent/.kakikake-path-changing
    if exists "$changing"; then fail "Incomplete PATH change. Inspect $changing"; fi
    hook='[ ! -f "$HOME/.kakikake-preview/env" ] || . "$HOME/.kakikake-preview/env" # Kakikake PATH'
    if exists "$record"; then
        [ -f "$record" ] && [ ! -L "$record" ] && [ -d "$dest" ] ||
            fail 'Incomplete PATH installation. Check the preview directory.'
        { read -r login && read -r kinds; } < "$record" || fail 'Invalid PATH receipt.'
        case "$login:$kinds" in
            .zshrc:[CEJ]|.profile:[CEJ][CEJ]|.bash_profile:[CEJ][CEJ]|.bash_login:[CEJ][CEJ]) ;;
            *) fail 'Invalid PATH receipt.' ;;
        esac
        verify_path
        managed=1
    else
        if exists "$parent/bin" || exists "$parent/env"; then
            fail 'Unmanaged bin or env in preview directory. Nothing overwritten.'
        fi
        [ "$operation" = install ] || return 0
        case "${SHELL:-}:$system" in
            zsh:*|*/zsh:*|:Darwin) login=.zshrc ;;
            bash:*|*/bash:*|:Linux)
                login=.profile
                if exists "$HOME/.bash_profile"; then login=.bash_profile
                elif exists "$HOME/.bash_login"; then login=.bash_login
                fi ;;
            *) fail 'Use bash or zsh for automatic PATH setup.' ;;
        esac
        kinds=
    fi
    if [ "$operation" = install ]; then
        if [ "$login" = .zshrc ] && [ "${ZDOTDIR-$HOME}" != "$HOME" ]; then
            fail 'Custom ZDOTDIR is unsupported. No shell settings changed.'
        fi
        other=$(command -v kakikake || :)
        case "$other" in
            ''|"$parent/bin/kakikake"|"$dest/kakikake") ;;
            *) fail 'Another kakikake command is on PATH. Nothing overwritten.' ;;
        esac
    fi
    profiles=$login
    if [ "$login" != .zshrc ]; then profiles=".bashrc $login"; fi
    work=$(mktemp -d "$parent/.kakikake-install.XXXXXXXX")
    mkdir "$work/check"
    for component in bin env .kakikake-path .kakikake-path-changing; do
        check_path_location "$parent/$component"
    done
    remaining=$kinds
    for name in $profiles; do
        kind=${remaining%"${remaining#?}"}
        prepare_profile
        remaining=${remaining#?}
        if [ "$managed" = 0 ]; then kinds=$kinds$kind; fi
    done
}

begin_path_change() {
    for name in $profiles; do profile_unchanged; done
    mkdir "$changing" || fail 'PATH change in progress or interrupted.'
}

check_idle() {
    # Require a positive control. A failed lsof must never mean "not running".
    command -v lsof >/dev/null || fail 'lsof is required to check for open files.'
    exec 3< "$1/$receipt" 4< "$1/kakikake" 5< "$1/README-ja.md" 6< "$1/$notice"
    if [ -n "$guide_en_sha" ]; then exec 7< "$1/README.md"; fi
    owners=$(exec 3<&- 4<&- 5<&- 6<&- 7<&-
        exec lsof -nP -t -- "$1/kakikake" "$1/README-ja.md" ${guide_en_sha:+"$1/README.md"} "$1/$receipt" "$1/$notice") ||
        fail 'Cannot check for open files. No running process was stopped.'
    exec 3<&- 4<&- 5<&- 6<&- 7<&-
    [ "$owners" = "$$" ] ||
        fail 'Files are in use. Stop this preview with watch stop and close its files first.'
}

remove_path() {
    [ "$managed" = 1 ] || return 0
    verify_path
    begin_path_change
    apply_profiles
    verify_path
    rm "$parent/bin/kakikake" "$parent/env" "$record"
    rmdir "$parent/bin" || printf 'Preserved additional files under %s/bin\n' "$parent"
    rmdir "$changing"
    printf 'Removed the Kakikake PATH lines. Open a new terminal to refresh PATH.\n'
}

remove_preview() {
    operation=remove
    platform
    inactive=0
    if [ -z "${KAKIKAKE_INSTALL_DIR+x}" ] && [ -n "${HOME:-}" ]; then
        parent=$HOME/.kakikake-preview
        active=
        if [ -d "$parent" ]; then
            check_parent "$HOME"
            check_parent "$parent"
            if exists "$parent/.kakikake-path-changing"; then fail 'Incomplete PATH change.'; fi
            if exists "$parent/.kakikake-path"; then
                [ ! -L "$parent/bin" ] || fail 'Unknown command directory.'
                active=$(active_release)
                (select_release "$active")
            fi
        fi
        chosen=${KAKIKAKE_UNINSTALL_VERSION:-${active:-$version}}
        select_release "$chosen"
        if [ -n "$active" ] && [ "$active" != "$version" ]; then inactive=1; fi
    elif [ -n "${KAKIKAKE_UNINSTALL_VERSION:-}" ]; then
        fail 'Select either the standard release or a custom directory.'
    fi
    locate
    if ! exists "$dest"; then
        if [ "$inactive" = 0 ] && [ "$custom" = 0 ] && { exists "$parent/.kakikake-path" || exists "$parent/.kakikake-path-changing"; }; then
            fail 'Incomplete PATH installation. Check the preview directory.'
        fi
        printf 'Kakikake %s not found at %s. Nothing removed.\n' "$version" "$dest"
        return
    fi
    matches "$dest" || fail "Unknown, changed or incomplete installation. Nothing removed at $dest"
    check_idle "$dest"
    trap cleanup_path EXIT
    trap 'exit 1' HUP INT TERM
    managed=0
    if [ "$inactive" = 0 ]; then prepare_path; fi
    # Detach the verified directory before removing any file. A failed or
    # interrupted removal stays visible to the next run, including install.
    mkdir "$pending" || fail 'Cannot reserve a private removal directory.'
    moved=$pending/$leaf
    trap 'cleanup_path; printf "Removal incomplete. Inspect %s and %s\n" "$dest" "$pending" >&2' EXIT
    mv -n "$dest" "$pending/"
    matches "$moved" || fail 'The directory changed. No files removed.'
    check_idle "$moved"
    remove_path
    cleanup_path
    rm "$moved/kakikake" "$moved/README-ja.md" ${guide_en_sha:+"$moved/README.md"} "$moved/$notice" "$moved/$receipt"
    rmdir "$moved"
    rmdir "$pending"
    if exists "$dest"; then fail 'The original destination is present. Inspect it before continuing.'; fi
    trap - EXIT HUP INT TERM
    printf 'Removed Kakikake %s from %s\n' "$version" "$dest"
    printf 'Parent directory, data, keys and other settings were left in place.\n'
}

# Keep the call last so a partial transfer cannot start a removal.
remove_preview
