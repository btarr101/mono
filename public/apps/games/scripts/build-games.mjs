import { execFileSync } from 'node:child_process'
import { cpSync, rmSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const appDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const repoRoot = path.resolve(appDir, '../../..')
const grapplDir = path.join(repoRoot, 'private/apps/grappl')
const grapplDist = path.join(grapplDir, 'dist')
const publicDir = path.join(appDir, 'public')

execFileSync('trunk', ['build', '--release', '--public-url', '/grappl/'], {
  cwd: grapplDir,
  stdio: 'inherit',
})

rmSync(path.join(publicDir, 'grappl'), { recursive: true, force: true })
rmSync(path.join(publicDir, 'assets'), { recursive: true, force: true })

cpSync(grapplDist, path.join(publicDir, 'grappl'), {
  recursive: true,
  filter: source => path.relative(grapplDist, source) !== 'assets' && path.basename(source) !== '.stage',
})

// Grappl's web runtime loads its assets from origin-root /assets/.
cpSync(path.join(grapplDist, 'assets'), path.join(publicDir, 'assets'), { recursive: true })
