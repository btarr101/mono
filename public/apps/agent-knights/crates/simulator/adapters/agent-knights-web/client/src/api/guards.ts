import type { GameEventUpdate, GameStateView, PublicGameState } from './types'

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null

const isPublicGameState = (value: unknown): value is PublicGameState => {
  if (!isRecord(value)) return false
  return (
    typeof value.game_id === 'string' &&
    typeof value.status === 'string' &&
    typeof value.phase === 'string' &&
    Array.isArray(value.players) &&
    Array.isArray(value.battlefield) &&
    Array.isArray(value.stack)
  )
}

export const isGameStateView = (value: unknown): value is GameStateView => {
  if (!isRecord(value) || !isRecord(value.state)) return false
  switch (value.view) {
    case 'public':
      return isPublicGameState(value.state)
    case 'seat':
      return (
        typeof value.state.seat === 'number' &&
        isPublicGameState(value.state.public) &&
        Array.isArray(value.state.hand)
      )
    case 'full':
      return isPublicGameState(value.state.public) && Array.isArray(value.state.hidden)
    default:
      return false
  }
}

export const isGameEventUpdate = (value: unknown): value is GameEventUpdate => {
  if (!isRecord(value)) return false
  const { metadata, state, messages } = value
  return (
    isRecord(metadata) &&
    typeof metadata.game_id === 'string' &&
    isGameStateView(state) &&
    isRecord(messages) &&
    Array.isArray(messages.messages)
  )
}
