# games

Static Mantine portal for `games.btarr.xyz`. The home page lists the games
hosted under this domain.

## Games

| Game   | Path       | Source                             |
| ------ | ---------- | ---------------------------------- |
| Grappl | `/grappl/` | `private/apps/grappl` (Trunk/wasm) |

## Development

```bash
pnpm install --filter games
pnpm --filter games dev
pnpm --filter games build
```

Both `dev` and `build` first run `scripts/build-games.mjs`, which builds Grappl
with `trunk build --release --public-url /grappl/` and copies it into the ignored
`public/` directory. Vite serves those files at `/grappl/` during development and
copies them into `dist/` for production. Vite emits the portal bundle under
`/static/` so it does not collide with `/assets/`, where Grappl loads its game
assets from.

## Deployment

`.github/workflows/games.yml` builds the portal and the Grappl wasm bundle in one
step, then uploads `dist/` to `/var/www/games.btarr.xyz`.

- CI checks out the `private` submodule with the read-only
  `MONO_PRIVATE_DEPLOY_KEY` deploy key.
- Nginx serves the portal from `/var/www/games.btarr.xyz` (see
  `public/services/btarr.xyz/ansible/files/nginx.conf`).
