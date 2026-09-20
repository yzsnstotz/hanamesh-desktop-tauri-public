#!/usr/bin/env bash
set -euo pipefail

repo_root=$(cd "$(dirname "$0")/../.." && pwd)
dest="$repo_root/src-tauri/resources/bundled-runtime"
mkdir -p "$dest"

dsh_name=hanamesh-dsh-runtime-0.1.0-rc.3.tgz
dsh_sha=454a7f99b2ec3f2bd423f9f74ee48247343c9620930a734af9befcc7e2b2ce97
pnpm_name=pnpm-11.7.0.tgz
pnpm_sha=deafa7ec98a1218b6a047289b92fbe2395c1e22d3495bb711653013218ee15ee

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)
    node_name=node-v24.13.1-darwin-arm64.tar.gz
    node_sha=8c039d59f2fec6195e4281ad5b0d02b9a940897b4df7b849c6fb48be6787bba6
    ;;
  Darwin-x86_64)
    node_name=node-v24.13.1-darwin-x64.tar.gz
    node_sha=527f0578d9812e7dfa225121bda0b1546a6a0e4b5f556295fc8299c272de5fbf
    ;;
  Linux-x86_64)
    node_name=node-v24.13.1-linux-x64.tar.gz
    node_sha=7ad28fb172a9ab0593f86c1a39e5c268d0d8fc3d6cb0167f455b5655a7a6e2fd
    ;;
  Linux-aarch64)
    node_name=node-v24.13.1-linux-arm64.tar.gz
    node_sha=4873459d7c9b28feaa1f0fade9bb9c81cb702670991ff80a51d805325c5e3456
    ;;
  *)
    echo "BUNDLED_RUNTIME_UNSUPPORTED_PLATFORM: $(uname -s)-$(uname -m)" >&2
    exit 2
    ;;
esac

verify() {
  local path=$1 expected=$2
  local actual
  actual=$(shasum -a 256 "$path" | awk '{print $1}')
  if [[ "$actual" != "$expected" ]]; then
    echo "BUNDLED_RUNTIME_HASH_MISMATCH: $path expected=$expected actual=$actual" >&2
    exit 3
  fi
}

stage() {
  local source=$1 target=$2 expected=$3 url=$4
  if [[ -f "$target" ]]; then
    verify "$target" "$expected"
    return
  fi
  local temp="$target.part"
  rm -f "$temp"
  if [[ -n "$source" && -f "$source" ]]; then
    cp "$source" "$temp"
  elif [[ "${O4_OFFLINE:-0}" == "1" ]]; then
    echo "BUNDLED_RUNTIME_MISSING: $target" >&2
    exit 4
  else
    curl --fail --location --retry 3 --output "$temp" "$url"
  fi
  verify "$temp" "$expected"
  mv "$temp" "$target"
}

default_dsh=$HOME/work/projects/hanamesh/hanamesh-dsh-runtime/artifacts/$dsh_name
stage "${HANAMESH_DSH_ARCHIVE:-$default_dsh}" "$dest/$dsh_name" "$dsh_sha" \
  "https://github.com/yzsnstotz/hanamesh-dsh-runtime/releases/download/v0.1.0-rc.3/$dsh_name"
stage "${HANAMESH_NODE_ARCHIVE:-}" "$dest/$node_name" "$node_sha" \
  "https://nodejs.org/dist/v24.13.1/$node_name"
stage "${HANAMESH_PNPM_ARCHIVE:-}" "$dest/$pnpm_name" "$pnpm_sha" \
  "https://registry.npmjs.org/pnpm/-/$pnpm_name"

echo "BUNDLED_RUNTIME_READY: $dest"
