#!/usr/bin/env bash
# Prints signed=true when every secret that signing and notarizing needs is set, and signed=false otherwise.
set -euo pipefail

missing=()
for name in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; do
  [ -n "${!name:-}" ] || missing+=("$name")
done

if [ ${#missing[@]} -eq 0 ]; then
  echo "signed=true"
else
  echo "::warning::This build will be unsigned. Missing secrets: ${missing[*]}" >&2
  echo "signed=false"
fi
