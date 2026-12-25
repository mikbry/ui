#!/bin/bash
# Makes the hosts of the upstream reference unreachable for the rest of a CI
# job, so that a step which starts to download from them fails at once and not
# on the day the website is down. Changes /etc/hosts, so it runs in CI only.
set -euo pipefail

if [ "${GITHUB_ACTIONS:-}" != true ]; then
  echo "block-reference-hosts.sh changes /etc/hosts and runs in CI only" >&2
  exit 1
fi

for host in ui.shadcn.com raw.githubusercontent.com; do
  printf '127.0.0.1 %s\n::1 %s\n' "$host" "$host" | sudo tee -a /etc/hosts >/dev/null
  addresses="$(getent ahosts "$host" | awk '{ print $1 }' | sort -u)"
  if [ -z "$addresses" ] || printf '%s\n' "$addresses" | grep -qvxE '127\.0\.0\.1|::1'; then
    echo "::error::$host still resolves to ${addresses:-nothing}"
    exit 1
  fi
  if curl --silent --output /dev/null --max-time 10 "https://$host/"; then
    echo "::error::$host still answers"
    exit 1
  fi
  echo "$host is blocked"
done
