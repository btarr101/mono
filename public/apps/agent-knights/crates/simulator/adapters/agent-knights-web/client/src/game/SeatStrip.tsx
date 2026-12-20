import type { FullPlayerHiddenState, PublicPlayerState } from '../api/types'
import { seatAvatar } from '../brand'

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
}: SeatStripProps) => (
  <div aria-label="Seats" className="seat-strip narrow-only">
    {players.map(player => {
      const hidden = hiddenBySeat.get(player.seat)
      const hand = hidden ? hidden.hand.length : player.hand_size
      const lib = hidden ? hidden.library.length : player.library_size
      const gy = player.graveyard.length
      return (
        <button
          aria-label={`${player.player_name}'s thoughts`}
          className={`seat-chip ${player.seat === activeSeat ? 'active' : ''}${player.eliminated ? ' eliminated' : ''}`}
          key={player.seat}
          title={`View ${player.player_name}'s thoughts`}
          type="button"
          onClick={() => onOpenThoughts(player.seat)}
        >
          <img alt="" src={seatAvatar(player.seat)} />
          <span className={`nm pn pn-${player.seat % 4}`}>{player.player_name}</span>
          <span className="life">{player.life}</span>
          {player.eliminated && <span className="defeated-tag">Defeated</span>}
          {pendingSeat === player.seat && (
            <span aria-hidden className="dots">
              <i />
              <i />
              <i />
            </span>
          )}
          <span className="extra">
            hand {hand} · lib {lib} · gy {gy}
          </span>
        </button>
      )
    })}
  </div>
)
