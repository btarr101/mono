import { useEffect, useMemo, useRef, useState } from 'react'

import type { HistoryEvent, PublicPlayerState, ThoughtRecord } from '../api/types'
import { seatAvatar } from '../brand'
import { thoughtStamp } from '../game/game-format'
import { GameSheet } from './GameSheet'
import { ProseText } from './ProseText'

interface ThoughtsModalProps {
  onClose: () => void
  players: PublicPlayerState[]
  thoughts: ThoughtRecord[]
  events: HistoryEvent[]
  initialSeat: number | null
}

export const ThoughtsModal = ({
  onClose,
  players,
  thoughts,
  events,
  initialSeat,
}: ThoughtsModalProps) => {
  const [seatFilter, setSeatFilter] = useState<number | null>(initialSeat)
  const endRef = useRef<HTMLDivElement>(null)

  const ordered = useMemo(
    () => thoughts.slice().sort((left, right) => left.thought_id - right.thought_id),
    [thoughts],
  )
  const filtered = ordered.filter(thought => seatFilter === null || thought.seat === seatFilter)
  const selectedName =
    seatFilter === null
      ? null
      : (players.find(player => player.seat === seatFilter)?.player_name ?? `Seat ${seatFilter}`)
  const title = selectedName ? `${selectedName}'s thoughts` : 'Thoughts'

  useEffect(() => {
    endRef.current?.scrollIntoView({ block: 'end' })
  }, [seatFilter, filtered.length])

  return (
    <GameSheet opened title={title} onClose={onClose}>
      <div className="sheet-sub">Private reasoning per seat — table talk lives in Talk.</div>
      <div aria-label="Filter thoughts by seat" className="chips">
        <button
          className={`chipbtn ${seatFilter === null ? 'on' : ''}`}
          type="button"
          onClick={() => setSeatFilter(null)}
        >
          All seats
        </button>
        {players.map(player => (
          <button
            className={`chipbtn ${seatFilter === player.seat ? 'on' : ''}`}
            key={player.seat}
            type="button"
            onClick={() => setSeatFilter(player.seat)}
          >
            {player.player_name}
          </button>
        ))}
      </div>
      {filtered.length === 0 && <p className="muted-empty">No thoughts recorded yet.</p>}
      {filtered.map(thought => {
        const name =
          players.find(player => player.seat === thought.seat)?.player_name ??
          `Seat ${thought.seat}`
        return (
          <div className={`thought-item thought-seat-${thought.seat % 4}`} key={thought.thought_id}>
            <img alt="" src={seatAvatar(thought.seat)} />
            <div>
              <div className="meta">
                <b className={`pn pn-${thought.seat % 4}`}>{name}</b> ·{' '}
                {thoughtStamp(thought, events)}
              </div>
              <p>
                <ProseText players={players} text={thought.text} />
              </p>
            </div>
          </div>
        )
      })}
      <div ref={endRef} />
    </GameSheet>
  )
}
