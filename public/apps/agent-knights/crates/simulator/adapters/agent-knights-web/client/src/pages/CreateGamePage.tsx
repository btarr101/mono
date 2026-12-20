import { useQuery, useQueryClient } from '@tanstack/react-query'
import type { FormEvent } from 'react'
import { useState } from 'react'
import { Link } from 'react-router'

import { apiErrorMessage } from '../api/client'
import { createGame, fetchCreateStatus } from '../api/games'
import type { CreatePhase, TableTalkModeRequest } from '../api/types'
import { seatAvatar, seatNames } from '../brand'
import { AdminGate } from '../components/AdminGate'
import { HandoffPanel } from '../components/HandoffPanel'
import { PhaseProgress, type ProgressPhase } from '../components/PhaseProgress'

interface SeatDraft {
  playerName: string
  deckInput: string
  deckName: string
}

const initialSeats = (): SeatDraft[] =>
  [0, 1, 2, 3].map(index => ({
    playerName: `Player ${index + 1}`,
    deckInput: '',
    deckName: '',
  }))

const createPhases: ReadonlyArray<ProgressPhase<CreatePhase>> = [
  { phase: 'resolving_decks', label: 'Resolving decks' },
  { phase: 'loading_cards', label: 'Loading cards' },
  { phase: 'validating_decks', label: 'Validating decks' },
  { phase: 'starting_engine', label: 'Starting engine' },
  { phase: 'ready', label: 'Ready' },
]

const tableTalkModes: ReadonlyArray<{ value: TableTalkModeRequest['table_talk']; label: string }> =
  [
    { value: 'off', label: 'Off' },
    { value: 'turn_start', label: 'Turn start' },
    { value: 'round_boundary', label: 'Round boundary' },
    { value: 'significant_event', label: 'Significant event' },
  ]

const parseTableTalkMode = (value: string): TableTalkModeRequest['table_talk'] =>
  tableTalkModes.find(option => option.value === value)?.value ?? 'round_boundary'

const CreateGameForm = () => {
  const queryClient = useQueryClient()

  const [seatCount, setSeatCount] = useState(4)
  const [seats, setSeats] = useState<SeatDraft[]>(initialSeats)
  const [tableTalk, setTableTalk] = useState<TableTalkModeRequest['table_talk']>('round_boundary')
  const [messageTimeout, setMessageTimeout] = useState('30')
  const [maxTurns, setMaxTurns] = useState('')
  const [baseSeed, setBaseSeed] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [creatingGameId, setCreatingGameId] = useState<string | null>(null)

  const creationQuery = useQuery({
    queryKey: ['creation', creatingGameId],
    queryFn: () => fetchCreateStatus(creatingGameId ?? ''),
    enabled: Boolean(creatingGameId),
    retry: false,
    refetchInterval: result => (result.state.data?.state === 'creating' ? 500 : false),
  })
  const creation = creationQuery.data ?? null

  const updateSeat = (index: number, patch: Partial<SeatDraft>) => {
    setSeats(previous =>
      previous.map((seat, seatIndex) => (seatIndex === index ? { ...seat, ...patch } : seat)),
    )
  }

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setError(null)
    const activeSeats = seats.slice(0, seatCount)
    if (activeSeats.some(seat => seat.deckInput.trim().length === 0)) {
      setError('Every seat needs a deck: paste a Moxfield/Archidekt URL or raw decklist text.')
      return
    }
    if (activeSeats.some(seat => seat.playerName.trim().length === 0)) {
      setError('Every seat needs a player name.')
      return
    }

    const timeoutSeconds = Number(messageTimeout)
    if (!Number.isFinite(timeoutSeconds) || timeoutSeconds <= 0) {
      setError('Message timeout must be a positive number of seconds.')
      return
    }
    const maxTurnsNumber = maxTurns.trim() === '' ? undefined : Number(maxTurns)
    const seedNumber = baseSeed.trim() === '' ? undefined : Number(baseSeed)
    if (
      maxTurns.trim() !== '' &&
      (!Number.isInteger(maxTurnsNumber) || (maxTurnsNumber ?? 0) < 1)
    ) {
      setError('Max turns must be a positive whole number.')
      return
    }
    if (baseSeed.trim() !== '' && (!Number.isInteger(seedNumber) || (seedNumber ?? -1) < 0)) {
      setError('Base seed must be a non-negative whole number.')
      return
    }

    const deckNames = activeSeats.map(seat => seat.deckName.trim())
    const haveDeckNames = deckNames.every(name => name.length > 0)

    setSubmitting(true)
    setError(null)
    try {
      const started = await createGame({
        decks: activeSeats.map(seat => seat.deckInput),
        player_names: activeSeats.map(seat => seat.playerName.trim()),
        deck_names: haveDeckNames ? deckNames : undefined,
        table_talk: tableTalk,
        message_timeout_ms: Math.round(timeoutSeconds * 1000),
        max_turns: maxTurnsNumber,
        base_seed: seedNumber,
      })
      queryClient.setQueryData(['creation', started.game_id], started)
      setCreatingGameId(started.game_id)
    } catch (caught) {
      setError(apiErrorMessage(caught))
    } finally {
      setSubmitting(false)
    }
  }

  if (creatingGameId) {
    if (creation?.state === 'ready' && creation.metadata && creation.seat_tokens) {
      const watchUrl =
        typeof window === 'undefined'
          ? `/games/${creation.game_id}`
          : `${window.location.origin}/games/${creation.game_id}`
      return (
        <div className="create-wrap">
          <div className="page-head">
            <h1>Game created</h1>
            <p>Hand the seat tokens to the agents, then open the public table.</p>
          </div>
          <div className="create-card handoff">
            <HandoffPanel
              showPrompts
              gameId={creation.game_id}
              seats={creation.metadata.seats}
              seatTokens={creation.seat_tokens}
              watchUrl={watchUrl}
            />
            <div className="admin-row actions-row">
              <Link className="btn primary" to={`/games/${creation.game_id}`}>
                Open live table
              </Link>
              <button className="btn" type="button" onClick={() => setCreatingGameId(null)}>
                Create another game
              </button>
              <Link className="btn" to="/">
                Live tables
              </Link>
            </div>
          </div>
        </div>
      )
    }

    const queryFailed = creationQuery.isError
    const creationFailed = creation?.state === 'failed'
    const failed = creationFailed || queryFailed
    return (
      <div className="create-wrap">
        <div className="page-head">
          <h1>{failed ? 'Could not create game' : 'Creating game'}</h1>
          <p>
            {failed
              ? 'Fix the deck inputs and try again.'
              : 'Resolving decks and loading cards in the background. Progress updates automatically.'}
          </p>
        </div>
        <div className="create-card">
          <p>
            {failed
              ? 'Creation failed.'
              : `${creation ? (createPhases.find(step => step.phase === creation.phase)?.label ?? 'Starting') : 'Starting'} — ${creation?.progress_percent ?? 0}%`}
          </p>
          <PhaseProgress
            currentPhase={creation?.phase ?? null}
            failed={failed}
            phases={createPhases}
            progressPercent={creation?.progress_percent ?? 0}
          />
          {queryFailed && (
            <div className="create-error">{apiErrorMessage(creationQuery.error)}</div>
          )}
          {creation?.message && <div className="create-error">{creation.message}</div>}
          <div className="admin-row actions-row">
            {queryFailed && (
              <button
                className="btn"
                disabled={creationQuery.isFetching}
                type="button"
                onClick={() => void creationQuery.refetch()}
              >
                {creationQuery.isFetching ? 'Retrying…' : 'Retry progress check'}
              </button>
            )}
            {creationFailed && creation.metadata && creation.seat_tokens && (
              <Link className="btn primary" to={`/games/${creation.game_id}`}>
                Open live table
              </Link>
            )}
            {failed && (
              <button className="btn" type="button" onClick={() => setCreatingGameId(null)}>
                Back to form
              </button>
            )}
            <Link className="btn" to="/">
              Live tables
            </Link>
          </div>
        </div>
      </div>
    )
  }

  return (
    <div className="create-wrap">
      <div className="page-head">
        <h1>Create game</h1>
        <p>Seats 2–4. Paste a Moxfield/Archidekt URL or raw decklist text for each seat.</p>
      </div>

      <form onSubmit={event => void submit(event)}>
        <div className="create-card">
          <div className="create-grid">
            <div>
              <span className="field-label">Seats</span>
              <div aria-label="Seat count" className="chips chips-tight" role="group">
                {[2, 3, 4].map(count => (
                  <button
                    aria-pressed={seatCount === count}
                    className={`chipbtn ${seatCount === count ? 'on' : ''}`}
                    key={count}
                    type="button"
                    onClick={() => setSeatCount(count)}
                  >
                    {count} seats
                  </button>
                ))}
              </div>
            </div>
            <div>
              <label className="field-label" htmlFor="table-talk">
                Table talk
              </label>
              <select
                className="field-select"
                id="table-talk"
                value={tableTalk}
                onChange={event => setTableTalk(parseTableTalkMode(event.target.value))}
              >
                {tableTalkModes.map(option => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="field-label" htmlFor="message-timeout">
                Message timeout (seconds)
              </label>
              <input
                className="field-input"
                id="message-timeout"
                min="1"
                type="number"
                value={messageTimeout}
                onChange={event => setMessageTimeout(event.target.value)}
              />
            </div>
            <div>
              <label className="field-label" htmlFor="max-turns">
                Max turns (optional)
              </label>
              <input
                className="field-input"
                id="max-turns"
                min="1"
                placeholder="default"
                type="number"
                value={maxTurns}
                onChange={event => setMaxTurns(event.target.value)}
              />
            </div>
            <div>
              <label className="field-label" htmlFor="base-seed">
                Base seed (optional)
              </label>
              <input
                className="field-input"
                id="base-seed"
                min="0"
                placeholder="random"
                type="number"
                value={baseSeed}
                onChange={event => setBaseSeed(event.target.value)}
              />
            </div>
          </div>
        </div>

        <div className="create-card">
          {seats.slice(0, seatCount).map((seat, index) => (
            <div className="create-seat" key={index}>
              <h3>
                <img alt="" src={seatAvatar(index)} />
                Seat {index} · {seatNames[index]}
              </h3>
              <div className="create-grid">
                <div>
                  <label className="field-label" htmlFor={`player-name-${index}`}>
                    Player name
                  </label>
                  <input
                    className="field-input"
                    id={`player-name-${index}`}
                    value={seat.playerName}
                    onChange={event => updateSeat(index, { playerName: event.target.value })}
                  />
                </div>
                <div>
                  <label className="field-label" htmlFor={`deck-name-${index}`}>
                    Deck name (optional)
                  </label>
                  <input
                    className="field-input"
                    id={`deck-name-${index}`}
                    placeholder="derived from deck"
                    value={seat.deckName}
                    onChange={event => updateSeat(index, { deckName: event.target.value })}
                  />
                </div>
                <div className="full">
                  <label className="field-label" htmlFor={`deck-input-${index}`}>
                    Deck URL or decklist
                  </label>
                  <textarea
                    className="field-textarea"
                    id={`deck-input-${index}`}
                    placeholder="https://www.moxfield.com/decks/… or paste a decklist"
                    value={seat.deckInput}
                    onChange={event => updateSeat(index, { deckInput: event.target.value })}
                  />
                </div>
              </div>
            </div>
          ))}
        </div>

        {error && <div className="create-error">{error}</div>}

        <div className="admin-row actions-row">
          <button className="btn primary" disabled={submitting} type="submit">
            {submitting ? 'Creating game…' : 'Create game'}
          </button>
          <Link className="btn" to="/">
            Cancel
          </Link>
        </div>
      </form>
    </div>
  )
}

export const CreateGamePage = () => (
  <AdminGate>
    <CreateGameForm />
  </AdminGate>
)
