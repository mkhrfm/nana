#!/bin/sh
# Keep execution at the end so an incomplete download cannot start installation.
die() {
    printf 'nana: %s\n' "$*" >&2
    exit 1
}

fetch() {
    curl -fsSL --proto '=https' --proto-redir '=https' -o "$2" "$1" </dev/null ||
        die "could not download $1"
}

main() (
    set -eu
    prefix=${HOME:?}/.local
    uninstall=no
    version=
    release=https://github.com/mkhrfm/nana/releases
    sums=$release/latest/download/SHA256SUMS
    while [ "$#" -gt 0 ]; do
        if [ "$1" = --uninstall ]; then
            uninstall=yes
            shift
            continue
        fi
        [ "$#" -ge 2 ] || die "expected --version VERSION or --prefix DIRECTORY"
        case $1 in
            --version)
                version=$2
                printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' ||
                    die "expected a version like 2026.1230.1"
                case $version in *[!0-9.]*) die "invalid version";; esac
                sums=$release/download/v$version/SHA256SUMS ;;
            --prefix) prefix=$2 ;;
            *) die "unknown option: $1" ;;
        esac
        shift 2
    done
    case $prefix in /*) ;; *) die "prefix must be an absolute path" ;; esac
    bin=$prefix/bin
    dest=$bin/nana
    receipt=$bin/.nana-install.sha256
    if [ "$uninstall" = yes ]; then
        [ -z "$version" ] || die "--version cannot be used with --uninstall"
        # Walk from the root before inspecting anything inside the directory.
        rest=${bin#/}
        path=
        while [ -n "$rest" ]; do
            part=${rest%%/*}
            rest=${rest#"$part"}
            rest=${rest#/}
            path=$path/$part
            [ ! -L "$path" ] || die "refusing symlink directory: $path"
        done
    fi
    for file in "$dest" "$receipt"; do
        if [ -L "$file" ] || { [ -e "$file" ] && [ ! -f "$file" ]; }; then
            die "refusing non-regular file: $file"
        fi
    done
    if [ "$uninstall" = yes ] && [ ! -e "$dest" ]; then
        printf 'Nana is not installed at %s\n' "$dest"
        exit 0
    fi
    if [ -f "$receipt" ]; then
        awk 'NR != 1 || length != 64 || /[^a-f0-9]/ {exit 1} END {if (!NR) exit 1}' "$receipt" ||
            die "invalid installer receipt: $receipt"
    fi
    if command -v sha256sum >/dev/null; then
        hash() { sha256sum < "$1"; }
    elif command -v shasum >/dev/null; then
        hash() { shasum -a 256 < "$1"; }
    else
        die "sha256sum or shasum is required"
    fi

    if [ "$uninstall" = yes ]; then
        [ -f "$receipt" ] || die "no installer receipt for $dest; check ownership and remove manually"
        actual=$(hash "$dest")
        [ "${actual%% *}" = "$(cat "$receipt")" ] ||
            die "installed file changed; refusing to remove $dest"
        rm -f "$dest"
        rm -f "$receipt"
        printf 'Removed %s\n' "$dest"
        exit 0
    fi

    case $(uname -s):$(uname -m) in
        Darwin:arm64) target=aarch64-apple-darwin ;;
        Linux:x86_64|Linux:aarch64|Linux:arm64)
            case $(uname -m) in x86_64) arch=x86_64 ;; *) arch=aarch64 ;; esac
            if getconf GNU_LIBC_VERSION >/dev/null 2>&1; then
                libc=gnu
            elif LC_ALL=C ldd --version 2>&1 | grep -qi musl; then
                libc=musl
            else
                die "cannot identify Linux libc (expected glibc or musl)"
            fi
            target=$arch-unknown-linux-$libc ;;
        *) die "unsupported OS or architecture" ;;
    esac
    mkdir -p "$bin"
    tmp=$(mktemp -d "$bin/.nana.XXXXXXXX")
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' HUP INT TERM
    fetch "$sums" "$tmp/sums"
    entry=$(awk -v target="$target" '
        NF == 2 && length($1) == 64 && $1 ~ /^[a-f0-9]+$/ &&
        $2 ~ ("^nana-v[0-9]+[.][0-9]+[.][0-9]+-" target "[.]tar[.]gz$") {
            print $1, $2
            count++
        }
        END { if (count != 1) exit 1 }
    ' "$tmp/sums") || die "expected one checksum for $target in $sums"
    archive=${entry#* }
    name=${archive%.tar.gz}
    tag=${name#nana-}
    tag=${tag%-"$target"}
    [ -z "$version" ] || [ "$tag" = "v$version" ] || die "unexpected release"
    printf 'Downloading %s\n' "$archive"
    fetch "$release/download/$tag/$archive" "$tmp/archive"
    actual=$(hash "$tmp/archive")
    [ "${actual%% *}" = "${entry%% *}" ] || die "SHA-256 mismatch"
    tar -xOzf "$tmp/archive" "$name/nana" > "$tmp/nana"
    chmod 755 "$tmp/nana"
    reported=$("$tmp/nana" --version </dev/null)
    [ "$reported" = "nana ${tag#v}" ] || die "unexpected binary version"
    digest=$(hash "$tmp/nana")
    printf '%s\n' "${digest%% *}" > "$tmp/receipt"
    mv -f "$tmp/nana" "$dest"
    mv -f "$tmp/receipt" "$receipt"
    printf 'Installed %s at %s\n' "$reported" "$dest"
    if [ "$(command -v nana || true)" != "$dest" ]; then
        printf 'Put %s first on PATH to use this installation.\n' "$bin"
    fi
)

main "$@"
