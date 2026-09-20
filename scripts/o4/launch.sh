#!/usr/bin/env bash
set -euo pipefail

usage() {
  printf 'usage: %s <official|built> <work-dir> [-- app-args...]\n' "$0" >&2
  exit 64
}

[ "$#" -ge 2 ] || usage
mode=$1
work=$2
shift 2

if [ "${1:-}" = "--" ]; then
  shift
fi

case "$mode" in
  official|built) ;;
  *) usage ;;
esac

mkdir -p "$work"
work=$(cd "$work" && pwd -P)
home_dir="$work/home"
dsh_home="$home_dir/hanamesh-home"
cache_root="$work/cache"
tmp_root="$work/tmp"
mkdir -p "$dsh_home" "$cache_root" "$tmp_root" "$home_dir/.local/bin"
npm_cache=$(mktemp -d "$cache_root/npm.XXXXXX")

if [ "$mode" = "official" ]; then
  app_binary=${O4_APP_BINARY:-/Applications/Deepseek Harness Desktop.app/Contents/MacOS/deepseek-harness-desktop}
  if lsof -nP -iTCP:3080 -sTCP:LISTEN 2>/dev/null | grep -q .; then
    printf 'O4_PORT_OCCUPIED: 3080 has a listener; refusing to launch\n' >&2
    exit 73
  fi
else
  app_binary=${O4_APP_BINARY:-$work/HanaMesh.app/Contents/MacOS/HanaMesh}
fi

if [ ! -x "$app_binary" ]; then
  printf 'O4_APP_NOT_EXECUTABLE: %s\n' "$app_binary" >&2
  exit 72
fi

port=${HANAMESH_PORT:-34580}
case "$port" in
  345[0-9][0-9]) ;;
  *) printf 'O4_PORT_OUT_OF_RANGE: %s is not in 345xx\n' "$port" >&2; exit 64 ;;
esac

offline_env=()
if [ "${O4_OFFLINE:-0}" = "1" ]; then
  # Deterministic acceptance-only offline mode: loopback port 9 has no proxy
  # listener, while NO_PROXY keeps the app's own local Harness traffic local.
  offline_env+=(
    "HTTP_PROXY=http://127.0.0.1:9"
    "HTTPS_PROXY=http://127.0.0.1:9"
    "ALL_PROXY=http://127.0.0.1:9"
    "NO_PROXY=127.0.0.1,localhost"
  )
fi

exec env -i \
  HOME="$home_dir" \
  DSH_HOME="$dsh_home" \
  HANAMESH_PORT="$port" \
  DSH_TELEMETRY_DISABLED=1 \
  npm_config_cache="$npm_cache" \
  NPM_CONFIG_USERCONFIG="$home_dir/.npmrc" \
  PNPM_HOME="$home_dir/.local/share/pnpm" \
  XDG_CACHE_HOME="$home_dir/.cache" \
  XDG_CONFIG_HOME="$home_dir/.config" \
  XDG_DATA_HOME="$home_dir/.local/share" \
  TMPDIR="$tmp_root" \
  PATH="/usr/bin:/bin:/usr/sbin:/sbin:$home_dir/.local/bin" \
  LANG="${LANG:-en_US.UTF-8}" \
  LC_ALL="${LC_ALL:-en_US.UTF-8}" \
  USER="${USER:-}" \
  LOGNAME="${LOGNAME:-${USER:-}}" \
  SHELL="${SHELL:-/bin/zsh}" \
  ${offline_env[@]+"${offline_env[@]}"} \
  "$app_binary" "$@"
