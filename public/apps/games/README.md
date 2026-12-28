# games

Static Mantine portal for `games.btarr.xyz`. The home page lists the games
hosted under this domain.

## Games

| Game   | Path       | Source                              |
| ------ | ---------- | ----------------------------------- |
| Grappl | `/grappl/` | `private/apps/grappl` (Trunk/wasm) |

## Development

```bash
pnpm install --filter games
pnpm --filter games dev
pnpm --filter games build
```

The built site lands in `dist/`. Vite emits its bundle under `/static/` so it
does not collide with `/assets/`.

## Deployment

`.github/workflows/games.yml` builds the portal and the Grappl wasm bundle, then
uploads both to `/var/www/games.btarr.xyz`.

- The Grappl build is produced by `trunk build --release --public-url /grappl/`
  from the `private` submodule. CI checks out the private repo with the
  read-only `MONO_PRIVATE_DEPLOY_KEY` deploy key.
- Grappl's web runtime loads its game assets from origin-root `/assets/`; the
  workflow copies `grappl/assets` there for that reason.
- Nginx serves the portal from `/var/www/games.btarr.xyz` (see
  `public/services/btarr.xyz/ansible/files/nginx.conf`).
