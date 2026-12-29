#!/bin/bash
# Prepares a Claude Code cloud session. Does nothing on your own computer.
[ "$CLAUDE_CODE_REMOTE" = true ] || exit 0
cd "$CLAUDE_PROJECT_DIR" && bash build/setup-linux.sh > /tmp/setup.log 2>&1 && tail -2 /tmp/setup.log || { echo "Setup did not finish. The end of /tmp/setup.log:"; tail -15 /tmp/setup.log; }
exit 0
