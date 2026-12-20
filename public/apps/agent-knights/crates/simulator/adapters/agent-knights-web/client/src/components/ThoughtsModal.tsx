import { useEffect, useMemo, useRef, useState } from 'react'

import type { HistoryEvent, PublicPlayerState, ThoughtRecord } from '../api/types'
import { seatAvatar, seatTone } from '../brand'
import { buildThoughtStampIndex, playerDisplayName, thoughtStamp } from '../game/game-format'
import { GameSheet } from './GameSheet'
import { ProseText } from './ProseText'

interface ThoughtsModalProps {
  onClose: () => void
  players: PublicPlayerState[]
  thoughts: ThoughtRecord[]
  events: HistoryEvent[]
  initialSeat: number | null
  hasOlder?: boolean
  loadingOlder?: boolean
  onLoadOlder?: () => void
}

export const ThoughtsModal = ({
  onClose,
  players,
  thoughts,
  events,
  initialSeat,
  hasOlder = false,
  loadingOlder = false,
  onLoadOlder,
}: ThoughtsModalProps) => {
  const [seatFilter, setSeatFilter] = useState<number | null>(initialSeat)
  const listRef = useRef<HTMLDivElement>(null)
  const autoLoadedSeat = useRef<number | null | undefined>(undefined)

  const ordered = useMemo(
    () => thoughts.slice().sort((left, right) => right.thought_id - left.thought_id),
    [thoughts],
  )
  const filtered = useMemo(
    () => ordered.filter(thought => seatFilter === null || thought.seat === seatFilter),
    [ordered, seatFilter],
  )
  const stampIndex = useMemo(() => buildThoughtStampIndex(events), [events])
  const selectedName = seatFilter === null ? null : playerDisplayName(players, seatFilter)
  const title = selectedName ? `${selectedName}'s thoughts` : 'Thoughts'

  useEffect(() => {
    autoLoadedSeat.current = undefined
    listRef.current?.scrollTo({ top: 0 })
  }, [seatFilter])

  // A seat switch resets pagination; if the current window has no thoughts for
  // that seat yet, pull one older page automatically so the tab isn't empty.
  useEffect(() => {
    if (!hasOlder || loadingOlder || !onLoadOlder || filtered.length > 0) return
    if (autoLoadedSeat.current === seatFilter) return
    autoLoadedSeat.current = seatFilter
    onLoadOlder()
  }, [seatFilter, filtered.length, hasOlder, loadingOlder, onLoadOlder])

  const handleScroll = () => {
    const list = listRef.current
    if (!list || !hasOlder || loadingOlder || !onLoadOlder) return
    if (list.scrollHeight - list.scrollTop - list.clientHeight < 120) {
      onLoadOlder()
    }
  }

  return (
    <GameSheet opened title={title} onClose={onClose}>
      <div className="sheet-sub">Private reasoning per seat — table talk lives in Talk.</div>
      <div aria-label="Filter thoughts by seat" className="chips" role="group">
        <button
          aria-pressed={seatFilter === null}
          className={`chipbtn ${seatFilter === null ? 'on' : ''}`}
          type="button"
          onClick={() => setSeatFilter(null)}
        >
          All seats
        </button>
        {players.map(player => (
          <button
            aria-pressed={seatFilter === player.seat}
            className={`chipbtn ${seatFilter === player.seat ? 'on' : ''}`}
            key={player.seat}
            type="button"
            onClick={() => setSeatFilter(player.seat)}
          >
            {player.player_name}
          </button>
        ))}
      </div>
      <div className="thoughts-list" ref={listRef} onScroll={handleScroll}>
        {filtered.length === 0 && !loadingOlder && (
          <p className="muted-empty">
            {hasOlder
              ? 'No thoughts in the loaded window yet — load older thoughts.'
              : 'No thoughts recorded yet.'}
          </p>
        )}
        {filtered.map(thought => {
          const name = playerDisplayName(players, thought.seat)
          return (
            <div
              className={`thought-item thought-seat-${seatTone(thought.seat)}`}
              key={thought.thought_id}
            >
              <img alt="" src={seatAvatar(thought.seat)} />
              <div>
                <div className="meta">
                  <b className={`pn pn-${seatTone(thought.seat)}`}>{name}</b> ·{' '}
                  {thoughtStamp(thought, stampIndex)}
                </div>
                <p>
                  <ProseText players={players} text={thought.text} />
                </p>
              </div>
            </div>
          )
        })}
        {loadingOlder && <p className="muted-empty">Loading older thoughts…</p>}
        {hasOlder && onLoadOlder && (
          <div className="load-more-row">
            <button className="btn" disabled={loadingOlder} type="button" onClick={onLoadOlder}>
              {loadingOlder ? 'Loading…' : 'Load older thoughts'}
            </button>
          </div>
        )}
      </div>
    </GameSheet>
  )
}
