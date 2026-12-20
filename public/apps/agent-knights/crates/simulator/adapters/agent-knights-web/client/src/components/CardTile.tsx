import { Tooltip } from '@mantine/core'

import type { GameObjectView } from '../api/types'
import { counterSummary, primaryCounterBadge } from '../game/game-format'
import { CardArt } from './CardArt'

interface CardTileProps {
  card: GameObjectView
  count?: number
  onOpen: (card: GameObjectView, count?: number) => void
}

export const CardTile = ({ card, count = 1, onOpen }: CardTileProps) => {
  const counterBadge = primaryCounterBadge(card.counters)
  const counterText = counterSummary(card.counters)
  const classes = ['tile']
  if (card.tapped) classes.push('tapped')
  if (card.face_down) classes.push('facedown')
  if (count > 1) classes.push('stack')

  const label = [
    card.name,
    card.tapped ? 'tapped' : null,
    card.face_down ? 'face-down' : null,
    card.is_commander ? 'commander' : null,
    count > 1 ? `×${count}` : null,
  ]
    .filter(Boolean)
    .join(', ')

  return (
    <button
      aria-label={label}
      className={classes.join(' ')}
      type="button"
      onClick={() => onOpen(card, count)}
    >
      <CardArt faceDown={card.face_down} name={card.name} />
      {count > 1 && (
        <Tooltip withArrow label={`${count} identical permanents grouped on the battlefield`}>
          <span className="count">×{count}</span>
        </Tooltip>
      )}
      {card.face_down && (
        <Tooltip withArrow label="Face-down permanent">
          <span className="flag">face-down</span>
        </Tooltip>
      )}
      {!card.face_down && counterBadge && (
        <Tooltip withArrow label={`Counters: ${counterText ?? counterBadge}`}>
          <span className="counter">{counterBadge}</span>
        </Tooltip>
      )}
      {card.is_commander && (
        <Tooltip withArrow label="Commander">
          <span className="cmd">★</span>
        </Tooltip>
      )}
      <span className="name">{card.name}</span>
      {card.power !== null && card.toughness !== null && (
        <Tooltip withArrow label={`Power / Toughness: ${card.power}/${card.toughness}`}>
          <span className="pt">
            {card.power}/{card.toughness}
          </span>
        </Tooltip>
      )}
    </button>
  )
}
