#!/usr/bin/env bash
# Starts multi-run with three harmless demo jobs on its own tmux socket.
# Uses a throwaway HOME and bash so none of your shell config shows up.
root="$(cd "$(dirname "$0")/../.." && pwd)"
export HOME="$(mktemp -d)" SHELL=/bin/bash PATH="$root/target/release:$PATH"
cd "$HOME"
exec multi-run --socket mr-demo \
  "for i in 1 2 3 4 5 6; do echo building step \$i; sleep 1; done" \
  "echo all checks passed" \
  "i=0; while true; do i=\$((i+1)); echo tick \$i; sleep 1; done"
