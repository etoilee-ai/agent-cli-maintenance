#!/bin/sh
# Private to one reviewed bootstrap. Never parse terminal output or change the
# installer's destination, retry policy, timeout, redirects or exit status.
root=${0%/*}
passthrough() {
  # The installer may put /bin before the private directory. Remove only
  # that directory, preserving the original order and literal path bytes.
  paths=:$PATH:
  while :; do
    case "$paths" in
      *:"$root":*) paths=${paths%%:"$root":*}:${paths#*:"$root":} ;;
      *) break ;;
    esac
  done
  [ "$paths" != ":$PATH:" ] || exec /usr/bin/curl "$@"
  paths=${paths#:}
  PATH=${paths%:}
  export PATH
  exec curl "$@"
}

case "$#:$1" in
  4:-fsSL)
    if [ "$2" = -o ]; then out=$3; url=$4
    elif [ "$3" = -o ]; then out=$4; url=$2
    else passthrough "$@"
    fi ;;
  8:-fsSL)
    [ "$2" = --connect-timeout ] && [ "$4" = --max-time ] && [ "$7" = -o ] ||
      passthrough "$@"
    url=$6; out=$8 ;;
  *) passthrough "$@" ;;
esac
case "$out" in /*) ;; *) passthrough "$@" ;; esac
case "${url##*/}" in
  codex-package-*-apple-darwin.tar.gz|codex-npm-darwin-*.tgz|claude|claude.zst) ;;
  *) passthrough "$@" ;;
esac
# Scripts use serial transfers. Publish only complete records by renaming them.
n=1
while [ -d "$root/$n" ] && [ "$n" -lt 16 ]; do n=$((n+1)); done
dir=$root/$n
/bin/mkdir "$dir" || passthrough "$@"
if [ ! -e "$out" ] && [ ! -L "$out" ]; then
  printf '%s' "$out" > "$dir/path.tmp" && /bin/mv "$dir/path.tmp" "$dir/path"
fi
# The raw response headers stay in the private directory, never in diagnostics.
# Ignore user curlrc so extra output, retries or transfers cannot distort a sample.
/usr/bin/curl -q --no-buffer --dump-header "$dir/headers" --write-out '%{size_download}' "$@" > "$dir/size"
status=$?
# Only these final sources in the pinned scripts abort on download failure.
# The Claude script exits 1, while Codex propagates its mirror's exit code.
# Never persist a URL or mistake a recoverable primary attempt for the cause.
if [ "$status" -gt 0 ] && [ "$status" -lt 126 ]; then
  case "$url" in
    https://downloads.claude.ai/claude-code-releases/*/darwin-*/claude)
      printf 1 > "$dir/expected-exit" ;;
    https://github.com/openai/codex/releases/download/rust-v*/codex-*)
      printf '%s' "$status" > "$dir/expected-exit" ;;
  esac
fi
printf '%s' "$status" > "$dir/status.tmp" && /bin/mv "$dir/status.tmp" "$dir/status"
exit "$status"
