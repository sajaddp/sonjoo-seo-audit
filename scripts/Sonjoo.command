#!/bin/sh

PATH="$PATH:$HOME/.cargo/bin"
export PATH

if ! command -v sonjoo >/dev/null 2>&1; then
    printf 'Install Sonjoo with cargo install --locked --path . from its checkout.\n' >&2
    exit 1
fi

sonjoo desktop || exit $?
while printf '\n[o] Open dashboard  [s] Status  [q] Stop and quit\n> ' && IFS= read -r choice; do
    case "$choice" in
        o) sonjoo desktop open ;;
        s) sonjoo desktop status ;;
        q) sonjoo desktop stop && exit 0 ;;
    esac
done
