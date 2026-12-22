import type { FullPlayerHiddenState, PublicPlayerState } from '../api/types'
import { seatTone } from '../brand'

export interface SeatSummary {
  player: PublicPlayerState
  tone: number
  hand: number
  library: number
  graveyard: number
  isActive: boolean
  isThinking: boolean
}

export const summarizeSeats = (
  players: PublicPlayerState[],
  hiddenBySeat: Map<number, FullPlayerHiddenState>,
  activeSeat: number | null,
  pendingSeat: number | null,
): SeatSummary[] =>
  players.map(player => {
    const hidden = hiddenBySeat.get(player.seat)
    return {
      player,
      tone: seatTone(player.seat),
      hand: hidden ? hidden.hand.length : player.hand_size,
      library: hidden ? hidden.library.length : player.library_size,
      graveyard: player.graveyard.length,
      isActive: player.seat === activeSeat,
      isThinking: pendingSeat === player.seat,
    }
  })
