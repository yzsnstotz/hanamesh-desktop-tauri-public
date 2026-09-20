#!/usr/bin/env bash
set -euo pipefail

repo_root=$(cd "$(dirname "$0")/.." && pwd)
tmp_root=$(mktemp -d /private/tmp/hm-o4-script-test.XXXXXX)
trap 'rm -rf "$tmp_root"' EXIT

fake_app="$tmp_root/fake-app"
capture="$tmp_root/env.txt"
work="$tmp_root/work"

cat >"$fake_app" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
capture=$1
{
  printf 'HOME=%s\n' "$HOME"
  printf 'DSH_HOME=%s\n' "$DSH_HOME"
  printf 'HANAMESH_PORT=%s\n' "$HANAMESH_PORT"
  printf 'npm_config_cache=%s\n' "$npm_config_cache"
  printf 'HTTPS_PROXY=%s\n' "${HTTPS_PROXY:-}"
  printf 'SECRET_PRESENT=%s\n' "${OPENAI_API_KEY:+yes}"
} >"$capture"
SH
chmod +x "$fake_app"

OPENAI_API_KEY=must-not-leak \
O4_OFFLINE=1 \
O4_APP_BINARY="$fake_app" \
  "$repo_root/scripts/o4/launch.sh" built "$work" -- "$capture"

grep -Fx "HOME=$work/home" "$capture"
grep -Fx "DSH_HOME=$work/home/hanamesh-home" "$capture"
grep -Fx 'HANAMESH_PORT=34580' "$capture"
grep -Fx 'HTTPS_PROXY=http://127.0.0.1:9' "$capture"
grep -Fx 'SECRET_PRESENT=' "$capture"
cache_path=$(sed -n 's/^npm_config_cache=//p' "$capture")
case "$cache_path" in
  "$work"/cache/npm.*) ;;
  *) printf 'unexpected cache path: %s\n' "$cache_path" >&2; exit 1 ;;
esac

proxy_capture="$tmp_root/proxy-env.txt"
proxy_work="$tmp_root/用户 路径"
HTTPS_PROXY=https://proxy.example.test:8443 \
O4_APP_BINARY="$fake_app" \
  "$repo_root/scripts/o4/launch.sh" built "$proxy_work" -- "$proxy_capture"
grep -Fx "HOME=$proxy_work/home" "$proxy_capture"
grep -Fx "DSH_HOME=$proxy_work/home/hanamesh-home" "$proxy_capture"
grep -Fx 'HTTPS_PROXY=https://proxy.example.test:8443' "$proxy_capture"

mkdir -p "$tmp_root/a/sub" "$tmp_root/b"
printf 'one\n' >"$tmp_root/a/sub/file"
snapshot="$tmp_root/snapshot.txt"
O4_SNAPSHOT_PATHS="$tmp_root/a:$tmp_root/b:$tmp_root/missing" \
  "$repo_root/scripts/o4/snapshot.sh" "$snapshot"

grep -F "$tmp_root/a/sub/file" "$snapshot"
grep -F "$tmp_root/missing MISSING" "$snapshot"
if grep -F 'one' "$snapshot" >/dev/null; then
  printf 'snapshot leaked file content\n' >&2
  exit 1
fi
