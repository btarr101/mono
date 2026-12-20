import type { GameObjectView } from '../api/types'
import { CardArt } from '../components/CardArt'
import { CardTile } from '../components/CardTile'

interface CardStackTileProps {
  card: GameObjectView
  attachments: GameObjectView[]
  onOpen: (card: GameObjectView, count?: number, attachments?: GameObjectView[]) => void
}

export const CardStackTile = ({ card, attachments, onOpen }: CardStackTileProps) => {
  const layers = attachments.slice(0, 3)
  const marginRight = Math.max(15, layers.length * 13 + 2)
  return (
    <div className={`tile-attach ${layers.length > 1 ? 'two' : ''}`} style={{ marginRight }}>
      {layers.map((attachment, index) => (
        <span
          aria-label={`Open ${card.name} with attached ${attachment.name}`}
          className={`attach-layer a${Math.min(index + 1, 3)}`}
          key={attachment.object_id}
          role="button"
          style={{
            transform: `translate(${(index + 1) * 13}px, ${(index + 1) * 10}px)`,
            zIndex: 2 - index,
          }}
          tabIndex={0}
          onClick={() => onOpen(card, 1, attachments)}
          onKeyDown={event => {
            if (event.key === 'Enter' || event.key === ' ') {
              event.preventDefault()
              onOpen(card, 1, attachments)
            }
          }}
        >
          <CardArt faceDown={attachment.face_down} name={attachment.name} />
        </span>
      ))}
      <CardTile card={card} count={1} onOpen={() => onOpen(card, 1, attachments)} />
    </div>
  )
}
