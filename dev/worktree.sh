# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
# Sourced by dev/run and dev/serve: who this checkout is, and where its build and state go in the cache volume.
#   TONALITY_WORKTREE    "main" for the primary checkout, else the worktree's directory name
#   TONALITY_TARGET_DIR  cargo's target directory inside the container (override to share one deliberately)
#   TONALITY_STATE_DIR   the dev server's sessions and asset records
if [ "$(git -C "$here" rev-parse --path-format=absolute --git-dir)" = "$(git -C "$here" rev-parse --path-format=absolute --git-common-dir)" ]; then
  TONALITY_WORKTREE=main
  : "${TONALITY_TARGET_DIR:=/cache/core/target}"
  : "${TONALITY_STATE_DIR:=/cache/core/state}"
else
  TONALITY_WORKTREE="$(basename "$here" | tr -c 'A-Za-z0-9_.\n-' '-')"
  : "${TONALITY_TARGET_DIR:=/cache/core-wt/$TONALITY_WORKTREE/target}"
  : "${TONALITY_STATE_DIR:=/cache/core-wt/$TONALITY_WORKTREE/state}"
fi
