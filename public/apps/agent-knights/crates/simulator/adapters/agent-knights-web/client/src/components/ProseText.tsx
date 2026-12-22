import { Fragment } from 'react'

interface ProseTextPlayer {
  seat: number
  player_name: string
}

interface ProseTextProps {
  text: string
  players: ProseTextPlayer[]
  cards?: Array<string | null | undefined>
  className?: string
}

interface CompiledProse {
  playerSeats: Map<string, number>
  cardNames: Set<string>
  pattern: RegExp | null
}

const escapeRegExp = (value: string) => value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

const cache = new Map<string, CompiledProse>()
const MAX_CACHE_ENTRIES = 64

const compileProse = (players: ProseTextPlayer[], cards?: Array<string | null | undefined>) => {
  const playerSeats = new Map<string, number>()
  for (const player of players) {
    const name = player.player_name.trim()
    if (name) playerSeats.set(name, player.seat)
  }
  const cardNames = new Set<string>()
  for (const raw of cards ?? []) {
    const name = raw?.trim()
    if (name) cardNames.add(name)
  }
  const names = Array.from(new Set([...playerSeats.keys(), ...cardNames])).sort(
    (left, right) => right.length - left.length,
  )
  const pattern =
    names.length === 0
      ? null
      : new RegExp(
          `((?<![\\p{L}\\p{N}_])(?:${names.map(escapeRegExp).join('|')})(?![\\p{L}\\p{N}_]))`,
          'gu',
        )
  return { playerSeats, cardNames, pattern }
}

const getCompiledProse = (
  key: string,
  players: ProseTextPlayer[],
  cards?: Array<string | null | undefined>,
) => {
  const cached = cache.get(key)
  if (cached) return cached
  const compiled = compileProse(players, cards)
  if (cache.size >= MAX_CACHE_ENTRIES) {
    const oldest = cache.keys().next().value
    if (oldest !== undefined) cache.delete(oldest)
  }
  cache.set(key, compiled)
  return compiled
}

export const ProseText = ({ text, players, cards, className }: ProseTextProps) => {
  const key = `${players
    .map(player => `${player.seat}:${player.player_name.trim()}`)
    .join('\u001f')}\u001e${(cards ?? []).map(name => name?.trim() ?? '').join('\u001f')}`
  const { playerSeats, cardNames, pattern } = getCompiledProse(key, players, cards)
  if (!pattern) return <Fragment>{text}</Fragment>

  const parts = text.split(pattern)
  return (
    <span className={className}>
      {parts.map((part, index) => {
        const seat = playerSeats.get(part)
        if (seat !== undefined) {
          return (
            <span className={`pn pn-${seat % 4}`} key={`${part}-${index}`}>
              {part}
            </span>
          )
        }
        if (cardNames.has(part)) {
          return (
            <span className="cn" key={`${part}-${index}`}>
              {part}
            </span>
          )
        }
        return <Fragment key={`text-${index}`}>{part}</Fragment>
      })}
    </span>
  )
}
