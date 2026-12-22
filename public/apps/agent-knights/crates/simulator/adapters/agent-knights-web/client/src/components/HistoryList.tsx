import { Select } from '@mantine/core'
import { useMemo, useState } from 'react'

import type { HistoryEvent, PublicPlayerState } from '../api/types'
import { seatAvatar, seatTone } from '../brand'
import { formatClock, phaseLabel, playerDisplayName } from '../game/game-format'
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

  const kinds = useMemo(
    () =>
      Array.from(
        new Set(
          events.flatMap(event => (event.payload.type === 'game' ? [event.payload.kind] : [])),
        ),
      ).sort(),
    [events],
  )

  const ordered = useMemo(
    () => events.slice().sort((left, right) => right.seq - left.seq),
    [events],
  )

  const filtered = useMemo(
    () =>
      ordered.filter(event => {
        if (event.payload.type === 'thought_recorded') {
          if (!includeThoughts) return false
          if (kindFilter !== 'all' && kindFilter !== 'thoughts') return false
          return seatFilter === null || event.payload.seat === seatFilter
        }
        if (kindFilter === 'thoughts') return false
        if (kindFilter !== 'all' && event.payload.kind !== kindFilter) return false
        if (seatFilter !== null && event.payload.actor !== seatFilter) return false
        return true
      }),
    [ordered, includeThoughts, kindFilter, seatFilter],
  )

  const seatOptions = useMemo(
    () => [
      { value: 'all', label: 'All seats' },
      ...players.map(player => ({ value: String(player.seat), label: player.player_name })),
    ],
    [players],
  )

  const kindOptions = useMemo(
    () => [
      { value: 'all', label: 'All events' },
      ...(includeThoughts ? [{ value: 'thoughts', label: 'Thoughts' }] : []),
      ...kinds.map(kind => ({ value: kind, label: kindLabel(kind) })),
    ],
    [includeThoughts, kinds],
  )

  return (
    <div className="history-list">
      <div className="log-filters">
        <label className="log-filter">
          <span>Seat</span>
          <Select
            allowDeselect={false}
            aria-label="Filter by seat"
            checkIconPosition="right"
            data={seatOptions}
            size="xs"
            value={seatFilter === null ? 'all' : String(seatFilter)}
            onChange={value => setSeatFilter(!value || value === 'all' ? null : Number(value))}
          />
        </label>
        <label className="log-filter">
          <span>Type</span>
          <Select
            allowDeselect={false}
            aria-label="Filter by kind"
            checkIconPosition="right"
            data={kindOptions}
            size="xs"
            value={kindFilter}
            onChange={value => setKindFilter(value ?? 'all')}
          />
        </label>
        {allowThoughtToggle && (
          <button
            aria-pressed={includeThoughts}
            className={`chipbtn filter-toggle ${includeThoughts ? 'on' : ''}`}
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
                <b className={`pn pn-${seatTone(payload.seat)}`}>
                  {playerDisplayName(players, payload.seat)}
                </b>{' '}
                <ProseText players={players} text={payload.text} />
              </span>
              {visibility && <span className="vis">{visibility}</span>}
            </div>
          )
        }

        const payload = event.payload
        const actorName = payload.actor === null ? null : playerDisplayName(players, payload.actor)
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
                  <b className={`pn pn-${seatTone(payload.actor)}`}>{actorName}</b>{' '}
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
