import type { GameObjectView } from '../api/types'
import { primaryCounterBadge } from '../game/game-format'
import { CardArt } from './CardArt'

interface CardTileProps {
  card: GameObjectView
  count?: number
  onOpen: (card: GameObjectView, count?: number) => void
}

export const CardTile = ({ card, count = 1, onOpen }: CardTileProps) => {
  const counterBadge = primaryCounterBadge(card.counters)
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
      title={card.name}
      type="button"
      onClick={() => onOpen(card, count)}
    >
      <CardArt faceDown={card.face_down} name={card.name} />
      {count > 1 && <span className="count">×{count}</span>}
      {card.face_down && <span className="flag">face-down</span>}
      {!card.face_down && counterBadge && <span className="counter">{counterBadge}</span>}
      {card.is_commander && <span className="cmd">★</span>}
      <span className="name">{card.name}</span>
      {card.power !== null && card.toughness !== null && (
        <span className="pt">
          {card.power}/{card.toughness}
        </span>
      )}
    </button>
  )
}
