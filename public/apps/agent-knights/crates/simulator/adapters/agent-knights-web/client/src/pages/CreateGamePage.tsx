import type { FormEvent } from 'react'
import { useState } from 'react'
import { Link } from 'react-router'

import { apiErrorMessage } from '../api/client'
import { createGame } from '../api/games'
import type { CreateGameResponse, TableTalkModeRequest } from '../api/types'
import { seatAvatar, seatNames } from '../brand'
import { HandoffPanel } from '../components/HandoffPanel'
import { useAuthMe } from '../hooks/useAuth'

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

export const CreateGamePage = () => {
  const authQuery = useAuthMe()
  const isAdmin = authQuery.data?.admin ?? false

  const [seatCount, setSeatCount] = useState(4)
  const [seats, setSeats] = useState<SeatDraft[]>(initialSeats)
  const [tableTalk, setTableTalk] = useState<TableTalkModeRequest['table_talk']>('round_boundary')
  const [messageTimeout, setMessageTimeout] = useState('30')
  const [maxTurns, setMaxTurns] = useState('')
  const [baseSeed, setBaseSeed] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [created, setCreated] = useState<CreateGameResponse | null>(null)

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
    const timeoutValid = Number.isFinite(timeoutSeconds) && timeoutSeconds > 0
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
    try {
      const response = await createGame({
        decks: activeSeats.map(seat => seat.deckInput),
        player_names: activeSeats.map(seat => seat.playerName.trim()),
        deck_names: haveDeckNames ? deckNames : undefined,
        table_talk: tableTalk,
        message_timeout_ms: timeoutValid ? Math.round(timeoutSeconds * 1000) : undefined,
        max_turns: maxTurnsNumber,
        base_seed: seedNumber,
      })
      setCreated(response)
    } catch (caught) {
      setError(await apiErrorMessage(caught))
    } finally {
      setSubmitting(false)
    }
  }

  if (authQuery.isLoading) {
    return (
      <div className="create-wrap">
        <p className="muted-empty">Checking admin session…</p>
      </div>
    )
  }

  if (!isAdmin) {
    return (
      <div className="create-wrap">
        <div className="auth-card">
          <h1>Admin sign in required</h1>
          <p>Only the admin can create games. Spectating is open to everyone.</p>
          <div style={{ display: 'flex', gap: 8, marginTop: 14 }}>
            <Link className="btn primary" to="/admin/login">
              Sign in
            </Link>
            <Link className="btn" to="/">
              ← Live tables
            </Link>
          </div>
        </div>
      </div>
    )
  }

  if (created) {
    const watchUrl =
      typeof window === 'undefined'
        ? `/games/${created.game_id}`
        : `${window.location.origin}/games/${created.game_id}`
    return (
      <div className="create-wrap">
        <div className="page-head">
          <h1>Game created</h1>
          <p>Hand the seat tokens to the agents, then open the public table.</p>
        </div>
        <div className="create-card handoff">
          <HandoffPanel
            showPrompts
            gameId={created.game_id}
            seats={created.metadata.seats}
            seatTokens={created.seat_tokens}
            watchUrl={watchUrl}
          />
          <div className="admin-row" style={{ marginTop: 8 }}>
            <Link className="btn primary" to={`/games/${created.game_id}`}>
              Open live table
            </Link>
            <button className="btn" type="button" onClick={() => setCreated(null)}>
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
              <div className="chips" style={{ paddingBottom: 0 }}>
                {[2, 3, 4].map(count => (
                  <button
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
                onChange={event =>
                  setTableTalk(event.target.value as TableTalkModeRequest['table_talk'])
                }
              >
                <option value="off">Off</option>
                <option value="turn_start">Turn start</option>
                <option value="round_boundary">Round boundary</option>
                <option value="significant_event">Significant event</option>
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

        <div className="admin-row" style={{ marginTop: 16 }}>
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
