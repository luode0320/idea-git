#!/usr/bin/env bash
set -euo pipefail

# tauri-action invokes its runner with "build" and the target arguments.
# Compile in the preceding step, before the signing environment is available.
if [[ "${1:-}" != build ]]; then
  exit 2
fi
shift

# Tauri's macOS signing reads APPLE_CERTIFICATE / APPLE_CERTIFICATE_PASSWORD with
# var_os, which counts a set-but-empty variable as configured. The workflow exports
# them as empty strings when the fork has no Apple certificate, so the bundler
# would run "security import -f pkcs12" with an empty certificate and fail.
# Unsetting the empty ones leaves the bundler on its unsigned path.
for name in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; do
  if [[ -z "${!name:-}" ]]; then
    unset "$name"
  fi
done

exec pnpm exec tauri bundle "$@"
