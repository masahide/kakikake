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
    metadata "${2:-$1/bin/kakikake}"
    metadata "$1/env"
    metadata "${3:-$1/.kakikake-path}"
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
        [ -f "$record" ] && [ ! -L "$record" ] ||
            fail 'Incomplete PATH installation. Check the preview directory.'
        { read -r login && read -r kinds; } < "$record" || fail 'Invalid PATH receipt.'
        case "$login:$kinds" in
            .zshrc:[CEJ]|.profile:[CEJ][CEJ]|.bash_profile:[CEJ][CEJ]|.bash_login:[CEJ][CEJ]) ;;
            *) fail 'Invalid PATH receipt.' ;;
        esac
        active=$(active_release)
        if [ "$active" != "$version" ]; then
            [ -z "${KAKIKAKE_INSTALL_DIR+x}" ] || fail 'Unset KAKIKAKE_INSTALL_DIR to update.'
            verify_previous
        else
            verify_path
        fi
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
    english=
    if [ -f "$1/README.md" ]; then english=$1/README.md; exec 7< "$english"; fi
    owners=$(exec 3<&- 4<&- 5<&- 6<&- 7<&-
        exec lsof -nP -t -- "$1/kakikake" "$1/README-ja.md" ${english:+"$english"} "$1/$receipt" "$1/$notice") ||
        fail 'Cannot check for open files. No running process was stopped.'
    exec 3<&- 4<&- 5<&- 6<&- 7<&-
    [ "$owners" = "$$" ]
}

verify_previous() {
    (
        select_release "$active"
        locate
        verify_path
        matches "$dest" || fail 'Previous installation changed. Nothing overwritten.'
    )
}

# Each row is ASCII with fixed-width octal path bytes. Keep even a trailing
# newline in a folder name, and never evaluate a path as shell input.
watch_args() {
    proof=${1%%:*}
    rest=${1#*:}
    interval=${rest%%:*}
    rest=${rest#*:}
    sync_secs=${rest%%:*}
    folder=$(printf '%b.' "${rest#*:}")
    folder=${folder%.}
}

paused=
switched=0
pause_watches() {
    rows=$("$dest/kakikake" watch upgrade-list "$parent/bin/kakikake") ||
        fail 'Cannot identify active watchers. Update cancelled.'
    for row in $rows; do
        watch_args "$row"
        result=0
        "$dest/kakikake" --vault "$folder" watch upgrade-stop "$proof" --json >/dev/null || result=$?
        case "$result" in
            0|8) paused="$row $paused" ;;
        esac
        [ "$result" = 0 ] || fail 'Cannot stop recording cleanly. Update cancelled.'
    done
    if [ -n "$paused" ]; then printf 'Paused active Kakikake watchers.\n'; fi
    # After a clean stop, wait for the old image to exit. lsof must see
    # this shell's own file descriptors even if no other process remains.
    attempts=0
    until check_idle "$parent/$active"; do
        attempts=$((attempts+1))
        [ "$attempts" -lt 5 ] || fail 'Previous installation still in use. Close the other files first.'
        sleep 1
    done
}

resume_watches() (
    if [ "$switched" = 0 ]; then
        select_release "$active"
        locate
    fi
    matches "$dest" || fail 'Cannot verify Kakikake for recording. Inspect the installation.'
    failed=0
    for row in $paused; do
        watch_args "$row"
        "$dest/kakikake" --vault "$folder" watch start --interval-ms "$interval" \
            --sync-interval-secs "$sync_secs" --json >/dev/null || failed=1
    done
    [ "$failed" = 0 ] || fail 'Check kakikake watch status and run kakikake watch start in affected folders.'
    printf 'Resumed Kakikake watchers on %s.\n' "$version"
)

finish_install() {
    code=$?
    trap - EXIT
    trap '' HUP INT TERM
    if [ -n "$paused" ]; then resume_watches || code=1; fi
    if [ -n "${stage:-}" ]; then cleanup; fi
    cleanup_path
    exit "$code"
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
            rm -f "$payload/$receipt" "$payload/$notice" "$payload/README-ja.md" ${guide_en_sha:+"$payload/README.md"} "$payload/kakikake"
            rmdir "$payload" || printf 'Staging files remain in %s\n' "$stage" >&2
        fi
        rm -f "$stage/$asset"
        rmdir "$stage" || printf 'Staging directory remains at %s\n' "$stage" >&2
    fi
}

switch_command() {
    verify_previous
    pause_watches
    verify_previous
    begin_path_change
    mkdir "$changing/new"
    ln -s "../$version/kakikake" "$changing/new/kakikake"
    next=$changing/new/.kakikake-path
    (set -C; path_receipt "$parent" "$changing/new/kakikake" "$next" > "$next")
    # Keep both originals until the new link and its inode-bound receipt agree.
    # An interruption leaves the marker and backups for inspection.
    mv -n "$parent/bin/kakikake" "$changing/"
    mv -n "$record" "$changing/"
    mv -n "$changing/new/kakikake" "$parent/bin/"
    mv -n "$next" "$parent/"
    if ! exists "$changing/new/kakikake" && ! exists "$next" && (verify_path); then
        switched=1
        rmdir "$changing/new"
        rm "$changing/kakikake" "$changing/.kakikake-path"
        rmdir "$changing"
        printf 'Updated Kakikake %s to %s. The earlier version folder was retained.\n' "$active" "$version"
    else
        fail "Incomplete command switch. Original link and receipt are in $changing"
    fi
}

publish_path() {
    [ "$custom" = 0 ] || return 0
    if [ "$managed" = 0 ]; then
        mkdir "$work/bin"
        ln -s "../$version/kakikake" "$work/bin/kakikake"
        path_env > "$work/env"
        path_receipt "$work" > "$work/.kakikake-path"
        begin_path_change
        for component in bin env .kakikake-path; do
            mv -n "$work/$component" "$parent/"
            if exists "$work/$component"; then fail "PATH destination appeared: $component"; fi
        done
        verify_path
        apply_profiles
        rmdir "$changing"
    elif [ "$active" != "$version" ]; then
        switch_command
    fi
    printf 'PATH for new terminals: %s\n' "$profiles"
    printf 'Use this terminal now:\n. "$HOME/.kakikake-preview/env"\n'
}

install_preview() {
    operation=install
    stage=
    platform
    check_runtime
    locate
    if exists "$dest"; then
        matches "$dest" || fail "Existing, changed or unknown installation. Nothing overwritten at $dest"
        trap finish_install EXIT
        trap 'exit 1' HUP INT TERM
        prepare_path
        publish_path
        printf 'Kakikake %s already installed at %s\n' "$version" "$dest"
        return
    fi
    stage=$(mktemp -d "$parent/.kakikake-install.XXXXXXXX") || fail 'Cannot create staging area.'
    payload=$stage/$leaf
    trap finish_install EXIT
    trap 'exit 1' HUP INT TERM
    prepare_path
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
    tar -xzf "$stage/$asset" -C "$payload" kakikake README-ja.md ${guide_en_sha:+"README.md"} "$notice" || fail 'Cannot extract archive.'
    chmod 700 "$payload/kakikake"
    chmod 600 "$payload/README-ja.md" ${guide_en_sha:+"$payload/README.md"} "$payload/$notice"
    make_receipt "$payload" > "$payload/$receipt"
    matches "$payload" || fail 'Extracted files do not match the preview.'
    if exists "$dest"; then fail 'A destination appeared. Nothing overwritten.'; fi
    # Same filesystem and same basename. -n never replaces an existing target.
    mv -n "$payload" "$parent/" || fail 'Cannot publish the installation.'
    if exists "$payload"; then fail 'Destination already exists. Nothing overwritten.'; fi
    matches "$dest" || fail "Cannot verify the installed files. Do not run them. Inspect $dest"
    publish_path
    printf 'Installed Kakikake %s at %s\n' "$version" "$dest"
    guide_name=README-ja.md
    if [ -n "$guide_en_sha" ]; then guide_name=README.md; fi
    printf 'See %s/%s\n' "$dest" "$guide_name"
}

# Keep the call last so a partial transfer cannot start the installation.
install_preview
