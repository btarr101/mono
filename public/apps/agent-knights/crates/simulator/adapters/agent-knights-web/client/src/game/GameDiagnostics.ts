import type { GameMetadata, GameStateView } from '../api/types'
import type { LiveConnection } from '../hooks/useGameLive'

export interface GameDiagnosticsLive {
  connection: LiveConnection
  viewer: GameStateView['view'] | null
  messages: number
  history_events: number
}

export interface GameDiagnostics {
  metadata: GameMetadata
  live: GameDiagnosticsLive | null
  pending_action_id: string | null
  last_error: string | null
}
