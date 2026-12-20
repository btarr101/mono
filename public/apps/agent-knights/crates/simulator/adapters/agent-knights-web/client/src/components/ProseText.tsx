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

const escapeRegExp = (value: string) => value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

export const ProseText = ({ text, players, cards, className }: ProseTextProps) => {
  const playerSeats = new Map<string, number>()
  for (const player of players) {
    const name = player.player_name.trim()
    if (name) playerSeats.set(name, player.seat)
  }
  const cardNames = new Set(
    (cards ?? []).filter((name): name is string => Boolean(name && name.trim())),
  )
  const names = Array.from(new Set([...playerSeats.keys(), ...cardNames])).sort(
    (left, right) => right.length - left.length,
  )
  if (names.length === 0) return <Fragment>{text}</Fragment>

  const pattern = new RegExp(`(${names.map(escapeRegExp).join('|')})`, 'g')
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
