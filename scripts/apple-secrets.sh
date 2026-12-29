#!/usr/bin/env bash
# Fails unless every secret that signing and notarizing needs is set. A release is never published unsigned.
set -euo pipefail

missing=()
for name in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; do
  [ -n "${!name:-}" ] || missing+=("$name")
done

if [ ${#missing[@]} -ne 0 ]; then
  echo "::error::Nothing is released without a signature. Missing secrets: ${missing[*]}" >&2
  exit 1
fi
