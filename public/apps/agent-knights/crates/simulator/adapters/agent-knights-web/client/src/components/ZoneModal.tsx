import type { GameObjectView } from '../api/types'
import { counterSummary } from '../game/game-format'
import { CardArt } from './CardArt'
import { EmptyZone } from './EmptyZone'
import { GameSheet } from './GameSheet'

interface ZoneModalProps {
  title: string
  subtitle?: string
  cards: GameObjectView[]
  emptyText: string
  onClose: () => void
  onSelectCard: (card: GameObjectView) => void
}

export const ZoneModal = ({
  title,
  subtitle,
  cards,
  emptyText,
  onClose,
  onSelectCard,
}: ZoneModalProps) => (
  <GameSheet opened title={title} onClose={onClose}>
    {subtitle && <div className="sheet-sub">{subtitle}</div>}
    {cards.length === 0 ? (
      <EmptyZone text={emptyText} />
    ) : (
      <div className="zone-list">
        {cards.map((card, index) => {
          const counters = counterSummary(card.counters)
          const flags = [
            card.tapped ? 'tapped' : null,
            card.face_down ? 'face-down' : null,
            card.is_commander ? 'commander' : null,
          ].filter(Boolean)
          return (
            <button
              className="zone-card"
              key={`${card.object_id}-${index}`}
              type="button"
              onClick={() => onSelectCard(card)}
            >
              <span className="zone-thumb" style={{ position: 'relative' }}>
                <CardArt faceDown={card.face_down} name={card.name} />
              </span>
              <div>
                <b>{card.name}</b>
                <span>
                  {card.type_line || 'Card'}
                  {counters ? ` · ${counters}` : ''}
                  {flags.length > 0 ? ` · ${flags.join(' · ')}` : ''}
                </span>
              </div>
            </button>
          )
        })}
      </div>
    )}
  </GameSheet>
)
