import { useState } from 'react'

import type { HistoryEvent, PublicPlayerState } from '../api/types'
import { seatAvatar } from '../brand'
import { formatClock, phaseLabel } from '../game/game-format'
import { ProseText } from './ProseText'

interface HistoryListProps {
  events: HistoryEvent[]
  players: PublicPlayerState[]
  showThoughts?: boolean
  allowThoughtToggle?: boolean
  hasOlder?: boolean
  loadingOlder?: boolean
  onLoadOlder?: () => void
}

const kindLabel = (kind: string) => {
  const spaced = kind.replace(/([a-z])([A-Z])/g, '$1 $2').replace(/[_-]+/g, ' ')
  return spaced.charAt(0).toUpperCase() + spaced.slice(1)
}

const visibilityLabel = (event: HistoryEvent) => {
  if (event.visibility.kind === 'seat') return `Seat ${event.visibility.seat}`
  if (event.visibility.kind === 'full_only') return 'Full only'
  return null
}

export const HistoryList = ({
  events,
  players,
  showThoughts = true,
  allowThoughtToggle = false,
  hasOlder = false,
  loadingOlder = false,
  onLoadOlder,
}: HistoryListProps) => {
  const [kindFilter, setKindFilter] = useState<string>('all')
  const [seatFilter, setSeatFilter] = useState<number | null>(null)
  const [includeThoughts, setIncludeThoughts] = useState(showThoughts)

  const kinds = Array.from(
    new Set(events.flatMap(event => (event.payload.type === 'game' ? [event.payload.kind] : []))),
  ).sort()

  const ordered = events.slice().sort((left, right) => right.seq - left.seq)
  const filtered = ordered.filter(event => {
    if (event.payload.type === 'thought_recorded') {
      if (!includeThoughts) return false
      if (kindFilter !== 'all' && kindFilter !== 'thoughts') return false
      return seatFilter === null || event.payload.seat === seatFilter
    }
    if (kindFilter === 'thoughts') return false
    if (kindFilter !== 'all' && event.payload.kind !== kindFilter) return false
    if (seatFilter !== null && event.payload.actor !== seatFilter) return false
    return true
  })

  const playerName = (seat: number) =>
    players.find(player => player.seat === seat)?.player_name ?? `Seat ${seat}`

  return (
    <div className="history-list">
      <div aria-label="Filter by seat" className="chips">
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
      <div aria-label="Filter by kind" className="chips">
        <button
          className={`chipbtn ${kindFilter === 'all' ? 'on' : ''}`}
          type="button"
          onClick={() => setKindFilter('all')}
        >
          All
        </button>
        {includeThoughts && (
          <button
            className={`chipbtn ${kindFilter === 'thoughts' ? 'on' : ''}`}
            type="button"
            onClick={() => setKindFilter('thoughts')}
          >
            Thoughts
          </button>
        )}
        {kinds.map(kind => (
          <button
            className={`chipbtn ${kindFilter === kind ? 'on' : ''}`}
            key={kind}
            type="button"
            onClick={() => setKindFilter(kind)}
          >
            {kindLabel(kind)}
          </button>
        ))}
        {allowThoughtToggle && (
          <button
            className={`chipbtn ${includeThoughts ? 'on' : ''}`}
            type="button"
            onClick={() => {
              if (includeThoughts && kindFilter === 'thoughts') setKindFilter('all')
              setIncludeThoughts(!includeThoughts)
            }}
          >
            {includeThoughts ? 'Hide thoughts' : 'Show thoughts'}
          </button>
        )}
      </div>

      {filtered.length === 0 && <p className="muted-empty">No events match these filters.</p>}

      {filtered.map(event => {
        const visibility = visibilityLabel(event)
        if (event.payload.type === 'thought_recorded') {
          const payload = event.payload
          return (
            <div className="event thought" key={event.seq}>
              <span className="t">{formatClock(event.occurred_at)}</span>
              <span className="txt">
                <img alt="" className="event-avatar" src={seatAvatar(payload.seat)} />
                <b className={`pn pn-${payload.seat % 4}`}>{playerName(payload.seat)}</b>{' '}
                <ProseText players={players} text={payload.text} />
              </span>
              {visibility && <span className="vis">{visibility}</span>}
            </div>
          )
        }

        const payload = event.payload
        const actorName = payload.actor === null ? null : playerName(payload.actor)
        const summaryMentionsActor =
          payload.actor !== null &&
          (payload.summary.includes(actorName ?? '') || payload.summary.includes('Seat'))
        const face = payload.phase ? phaseLabel(payload.phase) : null
        return (
          <div className="event" key={event.seq}>
            <span className="t">{formatClock(event.occurred_at)}</span>
            <span className="txt">
              {payload.actor !== null && !summaryMentionsActor && (
                <>
                  <b className={`pn pn-${payload.actor % 4}`}>{actorName}</b>{' '}
                </>
              )}
              <ProseText
                cards={[payload.object, payload.source]}
                players={players}
                text={payload.summary}
              />
              {face && <span className="event-phase"> · {face}</span>}
            </span>
            {visibility && <span className="vis">{visibility}</span>}
          </div>
        )
      })}

      {hasOlder && onLoadOlder && (
        <div className="load-more-row">
          <button className="btn" disabled={loadingOlder} type="button" onClick={onLoadOlder}>
            {loadingOlder ? 'Loading…' : 'Load older events'}
          </button>
        </div>
      )}
    </div>
  )
}
