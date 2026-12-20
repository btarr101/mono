#!/usr/bin/env bash
# Prints the Authorization header for the remote Agent Knights MCP server.
# Reads AGENT_KNIGHTS_MCP_API_KEY from the environment or one of the local
# (gitignored) .env files; never store the key in Zed settings.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(dirname "$script_dir")"

key="${AGENT_KNIGHTS_MCP_API_KEY:-}"
if [ -z "$key" ]; then
    for env_file in \
        "$repo_root/public/services/btarr.xyz/ansible/.env" \
        "$repo_root/public/apps/agent-knights/.env" \
        "$repo_root/.env"; do
        if [ -f "$env_file" ]; then
            key="$(sed -n 's/^[[:space:]]*AGENT_KNIGHTS_MCP_API_KEY[[:space:]]*=[[:space:]]*//p' "$env_file" | tr -d '\r' | head -n 1)"
            key="${key%\"}"
            key="${key#\"}"
            key="${key%\'}"
            key="${key#\'}"
            if [ -n "$key" ]; then
                break
            fi
        fi
    done
fi

if [ -z "$key" ]; then
    echo "AGENT_KNIGHTS_MCP_API_KEY not found in environment or local .env files" >&2
    exit 1
fi

printf 'Authorization: Bearer %s\n' "$key"
