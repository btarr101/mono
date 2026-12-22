import type { CSSProperties } from 'react'

import type { FullPlayerHiddenState, PublicPlayerState } from '../api/types'
import { seatAvatar, seatColorVar } from '../brand'
import { summarizeSeats } from './seatSummaries'
import { TurnTimer } from './TurnTimer'

interface SeatRailProps {
  players: PublicPlayerState[]
  hiddenBySeat: Map<number, FullPlayerHiddenState>
  activeSeat: number | null
  pendingSeat: number | null
  turnStartedAt: number | null
  onOpenThoughts: (seat: number) => void
}

export const SeatRail = ({
  players,
  hiddenBySeat,
  activeSeat,
  pendingSeat,
  turnStartedAt,
  onOpenThoughts,
}: SeatRailProps) => {
  const summaries = summarizeSeats(players, hiddenBySeat, activeSeat, pendingSeat)
  return (
    <aside aria-label="Seats" className="seat-rail wide-only">
      {summaries.map(summary => {
        const { player, tone, hand, library, graveyard, isActive, isThinking } = summary
        return (
          <button
            aria-label={`${player.player_name}'s thoughts`}
            className={`seat-card ${isActive ? 'active' : ''}${player.eliminated ? ' eliminated' : ''}`}
            key={player.seat}
            style={{ '--accent': seatColorVar(player.seat) } as CSSProperties}
            title={`View ${player.player_name}'s thoughts`}
            type="button"
            onClick={() => onOpenThoughts(player.seat)}
          >
            <img alt="" src={seatAvatar(player.seat)} />
            <div className="who">
              <b className={`pn pn-${tone}`}>{player.player_name}</b>
              <span>
                hand {hand} · lib {library} · gy {graveyard}
                {isThinking ? ' · thinking…' : ''}
              </span>
            </div>
            <div className="seat-meta">
              {player.eliminated && <span className="defeated-tag">Defeated</span>}
              <span className="life">{player.life}</span>
              {isActive && turnStartedAt !== null && (
                <TurnTimer className="seat-turn-timer" startedAt={turnStartedAt} />
              )}
            </div>
          </button>
        )
      })}
    </aside>
  )
}
