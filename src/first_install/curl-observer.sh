#!/bin/sh
# Private to one reviewed bootstrap. Never parse terminal output or change the
# installer's destination, retry policy, timeout, redirects or exit status.
case "$#:$1" in
  4:-fsSL)
    if [ "$2" = -o ]; then out=$3; url=$4
    elif [ "$3" = -o ]; then out=$4; url=$2
    else exec /usr/bin/curl "$@"
    fi ;;
  8:-fsSL)
    [ "$2" = --connect-timeout ] && [ "$4" = --max-time ] && [ "$7" = -o ] ||
      exec /usr/bin/curl "$@"
    url=$6; out=$8 ;;
  *) exec /usr/bin/curl "$@" ;;
esac
case "$out" in /*) ;; *) exec /usr/bin/curl "$@" ;; esac
case "${url##*/}" in
  codex-package-*-apple-darwin.tar.gz|codex-npm-darwin-*.tgz|claude|claude.zst) ;;
  *) exec /usr/bin/curl "$@" ;;
esac
# Scripts use serial transfers. Publish only complete records by renaming them.
root=${0%/*}
n=1
while [ -d "$root/$n" ] && [ "$n" -lt 16 ]; do n=$((n+1)); done
dir=$root/$n
/bin/mkdir "$dir" || exec /usr/bin/curl "$@"
if [ ! -e "$out" ] && [ ! -L "$out" ]; then
  printf '%s' "$out" > "$dir/path.tmp" && /bin/mv "$dir/path.tmp" "$dir/path"
fi
# The raw response headers stay in the private directory, never in diagnostics.
# Ignore user curlrc so extra output, retries or transfers cannot distort a sample.
/usr/bin/curl -q --no-buffer --dump-header "$dir/headers" --write-out '%{size_download}' "$@" > "$dir/size"
status=$?
printf '%s' "$status" > "$dir/status.tmp" && /bin/mv "$dir/status.tmp" "$dir/status"
exit "$status"
