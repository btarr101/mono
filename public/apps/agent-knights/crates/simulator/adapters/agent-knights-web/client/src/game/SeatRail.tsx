import type { CSSProperties } from 'react'

import type { FullPlayerHiddenState, PublicPlayerState } from '../api/types'
import { seatAvatar } from '../brand'

interface SeatRailProps {
  players: PublicPlayerState[]
  hiddenBySeat: Map<number, FullPlayerHiddenState>
  activeSeat: number | null
  pendingSeat: number | null
  onOpenThoughts: (seat: number) => void
}

export const SeatRail = ({
  players,
  hiddenBySeat,
  activeSeat,
  pendingSeat,
  onOpenThoughts,
}: SeatRailProps) => (
  <aside aria-label="Seats" className="seat-rail wide-only">
    {players.map(player => {
      const hidden = hiddenBySeat.get(player.seat)
      const hand = hidden ? hidden.hand.length : player.hand_size
      const lib = hidden ? hidden.library.length : player.library_size
      const gy = player.graveyard.length
      return (
        <button
          aria-label={`${player.player_name}'s thoughts`}
          className={`seat-card ${player.seat === activeSeat ? 'active' : ''}`}
          key={player.seat}
          style={{ '--accent': `var(--seat-${player.seat % 4})` } as CSSProperties}
          title={`View ${player.player_name}'s thoughts`}
          type="button"
          onClick={() => onOpenThoughts(player.seat)}
        >
          <img alt="" src={seatAvatar(player.seat)} />
          <div className="who">
            <b className={`pn pn-${player.seat % 4}`}>{player.player_name}</b>
            <span>
              hand {hand} · lib {lib} · gy {gy}
              {pendingSeat === player.seat ? ' · thinking…' : ''}
            </span>
          </div>
          <span className="life">{player.life}</span>
        </button>
      )
    })}
  </aside>
)
