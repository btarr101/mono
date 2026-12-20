#!/usr/bin/env bash
# Prints the Authorization header for the remote Agent Knights MCP server.
# The canonical local source for AGENT_KNIGHTS_MCP_API_KEY is the gitignored
# btarr.xyz Ansible .env file; never store the key in Zed settings.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(dirname "$script_dir")"
env_file="$repo_root/public/services/btarr.xyz/ansible/.env"

if [ ! -f "$env_file" ]; then
    echo "missing $env_file (copy ansible/.env.example and set AGENT_KNIGHTS_MCP_API_KEY)" >&2
    exit 1
fi

key="$(sed -n 's/^[[:space:]]*AGENT_KNIGHTS_MCP_API_KEY[[:space:]]*=[[:space:]]*//p' "$env_file" | tr -d '\r' | head -n 1)"
key="${key%\"}"
key="${key#\"}"
key="${key%\'}"
key="${key#\'}"

if [ -z "$key" ]; then
    echo "AGENT_KNIGHTS_MCP_API_KEY not found in $env_file" >&2
    exit 1
fi

printf 'Authorization: Bearer %s\n' "$key"
