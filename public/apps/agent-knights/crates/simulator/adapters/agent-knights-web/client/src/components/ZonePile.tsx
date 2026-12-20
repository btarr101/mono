import { Tooltip } from '@mantine/core'

import type { GameObjectView } from '../api/types'
import { brand } from '../brand'
import { CardArt } from './CardArt'

export type PileKind = 'library' | 'graveyard' | 'exile' | 'command'

interface ZonePileProps {
  kind: PileKind
  count?: number
  cards?: GameObjectView[]
  tax?: number
  onOpen: () => void
}

const labels: Record<PileKind, string> = {
  library: 'Library',
  graveyard: 'Graveyard',
  exile: 'Exile',
  command: 'Command',
}

const classNames: Record<PileKind, string> = {
  library: 'lib',
  graveyard: 'gy',
  exile: 'ex',
  command: 'cmd',
}

export const ZonePile = ({ kind, count, cards, tax, onOpen }: ZonePileProps) => {
  const label = labels[kind]
  const topCard = kind === 'command' ? cards?.[0] : cards?.[cards.length - 1]
  const aria = count === undefined ? label : `${label}, ${count} ${count === 1 ? 'card' : 'cards'}`
  const tooltip =
    kind === 'command' && tax !== undefined
      ? `${aria} · Commander tax: +${tax} mana to cast the commander from the command zone`
      : aria

  return (
    <Tooltip multiline withArrow label={tooltip} maw={260}>
      <button
        aria-label={aria}
        className={`pile ${classNames[kind]}`}
        type="button"
        onClick={onOpen}
      >
        {kind === 'library' ? (
          <img
            alt=""
            className="back-art"
            src={brand.scryfallCardBack}
            onError={event => {
              event.currentTarget.src = brand.cardBack
            }}
          />
        ) : topCard ? (
          <CardArt name={topCard.name} />
        ) : (
          <span className="back-art" />
        )}
        {count !== undefined && count > 0 && <span className="cnt">{count}</span>}
        {kind === 'command' && <span className="cmdstar">★</span>}
        {kind === 'command' && tax !== undefined && <span className="tax">Tax {tax}</span>}
        <span className="zlab">{label}</span>
      </button>
    </Tooltip>
  )
}
