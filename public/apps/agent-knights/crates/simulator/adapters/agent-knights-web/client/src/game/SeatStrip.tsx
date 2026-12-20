import type { FullPlayerHiddenState, PublicPlayerState } from '../api/types'
import { seatAvatar } from '../brand'
import { summarizeSeats } from './seatSummaries'

interface SeatStripProps {
  players: PublicPlayerState[]
  hiddenBySeat: Map<number, FullPlayerHiddenState>
  activeSeat: number | null
  pendingSeat: number | null
  onOpenThoughts: (seat: number) => void
}

export const SeatStrip = ({
  players,
  hiddenBySeat,
  activeSeat,
  pendingSeat,
  onOpenThoughts,
}: SeatStripProps) => {
  const summaries = summarizeSeats(players, hiddenBySeat, activeSeat, pendingSeat)
  return (
    <div aria-label="Seats" className="seat-strip narrow-only">
      {summaries.map(summary => {
        const { player, tone, hand, library, graveyard, isActive, isThinking } = summary
        return (
          <button
            aria-label={`${player.player_name}'s thoughts`}
            className={`seat-chip ${isActive ? 'active' : ''}${player.eliminated ? ' eliminated' : ''}`}
            key={player.seat}
            title={`View ${player.player_name}'s thoughts`}
            type="button"
            onClick={() => onOpenThoughts(player.seat)}
          >
            <img alt="" src={seatAvatar(player.seat)} />
            <span className={`nm pn pn-${tone}`}>{player.player_name}</span>
            <span className="life">{player.life}</span>
            {player.eliminated && <span className="defeated-tag">Defeated</span>}
            {isThinking && (
              <span aria-hidden className="dots">
                <i />
                <i />
                <i />
              </span>
            )}
            <span className="extra">
              hand {hand} · lib {library} · gy {graveyard}
            </span>
          </button>
        )
      })}
    </div>
  )
}
