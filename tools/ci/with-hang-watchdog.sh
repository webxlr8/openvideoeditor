#!/usr/bin/env bash
# Runs a command with tools/ci/hang-watchdog.ps1 watching the test binaries it starts (Windows only; elsewhere the
# command runs as it is). A test binary that runs longer than the limit gets its thread stacks printed, a dump saved
# to hang-dumps/, and is stopped, so a stuck test fails the step within minutes instead of holding the job for hours.
#
#   tools/ci/with-hang-watchdog.sh <minutes> <command> [arguments...]
set -u
minutes="$1"
shift
if [ "${RUNNER_OS:-}" != "Windows" ] && [ "${OS:-}" != "Windows_NT" ]; then
  exec "$@"
fi
here="$(cd "$(dirname "$0")" && pwd)"
dumps() { ls hang-dumps/*.dmp 2>/dev/null | wc -l; }
before=$(dumps)
pwsh -NoProfile -File "$here/hang-watchdog.ps1" -Minutes "$minutes" -Out hang-dumps &
watchdog=$!
"$@"
status=$?
kill "$watchdog" 2>/dev/null
wait "$watchdog" 2>/dev/null
# A binary the watchdog stopped fails its own run, but say so once more at the end of the step.
if [ "$(dumps)" -gt "$before" ]; then
  echo "::error::stuck test binaries were stopped (dumps in the hang-dumps artifact): $(cd hang-dumps && ls *.dmp | tr '\n' ' ')"
  status=1
fi
exit "$status"
