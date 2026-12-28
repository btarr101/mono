# btarr.xyz infrastructure

Deployment for services hosted on the `btarr.xyz` DigitalOcean droplet.

## Layout

```text
public/services/btarr.xyz/
├── deploy.sh                 # terraform apply + ansible playbook runner
├── terraform/                # droplet, DNS, S3 backend, cloud-init
└── ansible/
    ├── group_vars/all.yml    # secret lookups from ansible/.env
    ├── main.yml              # users, tools, services, nginx
    ├── playbooks/            # service playbooks (one per service)
    └── files/                # systemd units and nginx.conf
```

## Deployment flow

CI runs `.github/workflows/btarr_xyz.yml` on `main` when
`public/services/btarr.xyz/**` or that workflow changes. It applies Terraform
and then `deploy.sh` runs the full Ansible playbook (`main.yml`) against the
droplet. Service binaries are deployed separately by their own workflows
(`controlmylights.yml`, `the_peoples_edh_bracket.yml`, `agent_knights.yml`)
which SCP the release binary and restart the matching systemd unit.

Services and hostnames:

| Service                   | Domain                           | Local upstream   | Unit                              |
| ------------------------- | -------------------------------- | ---------------- | --------------------------------- |
| `controlmylights`         | `controlmylights.btarr.xyz`      | `127.0.0.1:3000` | `controlmylights.service`         |
| `the_peoples_edh_bracket` | `thepeoplesedhbracket.btarr.xyz` | `127.0.0.1:3001` | `the_peoples_edh_bracket.service` |
| `agent_knights`           | `agentknights.btarr.xyz`         | `127.0.0.1:8787` | `agent_knights.service`           |

Static sites are uploaded to `/var/www/<domain>` by their own workflows instead
of running a service:

| Site                  | Workflow         |
| --------------------- | ---------------- |
| `stacktask.btarr.xyz` | `stack_task.yml` |
| `games.btarr.xyz`     | `games.yml`      |

Nginx uses the wildcard `*.btarr.xyz` Let's Encrypt certificate. The
`agentknights.btarr.xyz` server block disables proxy buffering and raises
`proxy_read_timeout` to `1h` for the SSE event stream.

## Agent Knights service

- Installed at `/opt/agent_knights/bin/agent_knights`.
- Runs `agent_knights web` as user `svc` with `WorkingDirectory=/opt/agent_knights`
  and `/opt/agent_knights/.env`. `web` mode serves the embedded React UI,
  HTTP/SSE API, and MCP Streamable HTTP endpoint at `/mcp` without requiring an
  MCP stdio client; `all` mode would exit under systemd because stdin is
  `/dev/null`. Off-box agents connect to
  `https://agentknights.btarr.xyz/mcp`. Admin MCP tools (`create_game`,
  `resume_game`, `get_resume_status`) require
  `Authorization: Bearer <AGENT_KNIGHTS_MCP_API_KEY>`; seat/public tools use the
  normal per-game tokens without the shared bearer header.
- State is split between Postgres and `/opt/agent_knights/data/`:
    - Postgres database `agent_knights` (role `agent_knights` on `127.0.0.1:5432`) — persisted games, action logs, histories, thoughts, messages; selected via `DATABASE_URL`
    - `cards.json` — Scryfall oracle catalog (~203 MB); synced daily by cron and
      on first deploy when missing
    - `agent_knights.sqlite3` — legacy pre-P9.5 SQLite store, no longer read when `DATABASE_URL` is set
- Environment written to `/opt/agent_knights/.env` by
  `ansible/playbooks/services/agent_knights.yml`:

    | Ansible env var                     | Service env var                     |
    | ----------------------------------- | ----------------------------------- |
    | `AGENT_KNIGHTS_SIGNING_SECRET`      | `AGENT_KNIGHTS_SIGNING_SECRET`      |
    | `AGENT_KNIGHTS_PG_PASSWORD`         | (embedded in `DATABASE_URL`)        |
    | `AGENT_KNIGHTS_MCP_API_KEY`         | `AGENT_KNIGHTS_MCP_API_KEY`         |
    | `AGENT_KNIGHTS_ADMIN_USERNAME`      | `AGENT_KNIGHTS_ADMIN_USERNAME`      |
    | `AGENT_KNIGHTS_ADMIN_PASSWORD_HASH` | `AGENT_KNIGHTS_ADMIN_PASSWORD_HASH` |
    | `AGENT_KNIGHTS_TTS_ADAPTER`         | `AGENT_KNIGHTS_TTS_ADAPTER`         |
    | `AGENT_KNIGHTS_TTS_VOICES`          | `AGENT_KNIGHTS_TTS_VOICES`          |
    | `AGENT_KNIGHTS_TTS_ADMIN_VOICE`     | `AGENT_KNIGHTS_TTS_ADMIN_VOICE`     |
    | `AGENT_KNIGHTS_TTS_API_KEY`         | `AGENT_KNIGHTS_TTS_API_KEY`         |
    | `DEEPSEEK_API_KEY`                  | `AGENT_KNIGHTS_AGENT_API_KEY`       |

    The playbook also sets `DATABASE_URL` (pointing at the local `agent_knights`
    Postgres database), `AGENT_KNIGHTS_CARDS_PATH`, `AGENT_KNIGHTS_WEB_ADDR=127.0.0.1:8787`, and
    `AGENT_KNIGHTS_MCP_ALLOWED_HOSTS=agentknights.btarr.xyz,localhost,127.0.0.1`.
    `services/postgres.yml` creates the `agent_knights` role/database alongside
    `the_peoples_edh_bracket`. TTS narration is enabled by the `AGENT_KNIGHTS_TTS_*` GitHub
    `prod` environment variables (`AGENT_KNIGHTS_TTS_ADAPTER`, `AGENT_KNIGHTS_TTS_VOICES`,
    `AGENT_KNIGHTS_TTS_ADMIN_VOICE`) plus `AGENT_KNIGHTS_TTS_API_KEY` sourced from the repository
    `OPENAI_API_KEY` secret. Integrated seat agents use DeepSeek via the
    `DEEPSEEK_API_KEY` secret (also in `.env` for local deploys) written to
    `/opt/agent_knights/.env` as `AGENT_KNIGHTS_AGENT_API_KEY`; which seats are
    `external` vs `integrated` (and their startup prompts) is chosen per game in
    the admin game settings / create-game UI.

CI runs `.github/workflows/agent_knights.yml` on `main` when
`public/apps/agent-knights/**` or that workflow changes: it builds the Vite
client, refreshes embedded assets (`touch .../assets.rs`), builds the Rust
binary in release mode, uploads `agent-knights-simulator`, installs it on the
droplet, syncs cards if needed, and restarts the service.

The droplet is sized `s-2vcpu-4gb` in `terraform/droplet.tf` to accommodate the
card catalog, persisted game state, and web/SSE polling load.

## Configuration

Copy `ansible/.env.example` to `ansible/.env` and fill in the values. Ansible
reads them through the custom `dotenv` lookup plugin; GitHub Actions provides
the same keys as secrets/vars (see `.github/workflows/btarr_xyz.yml`). This is
also the single local source for `AGENT_KNIGHTS_MCP_API_KEY` used by Zed's
`agent-knights-remote` context server via `.zed/agent-knights-mcp-header.sh`.
