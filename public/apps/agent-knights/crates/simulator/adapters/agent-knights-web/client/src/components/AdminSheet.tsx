import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'

import { apiErrorMessage } from '../api/client'
import { clearMessageRound, endGame, fetchHandoff } from '../api/games'
import type { GameMetadata, MessageRoundView } from '../api/types'
import type { GameDiagnostics } from '../game/GameDiagnostics'
import { useLogoutMutation } from '../hooks/useAuth'
import type { LiveConnection } from '../hooks/useGameLive'
import { GameSheet } from './GameSheet'
import { HandoffPanel } from './HandoffPanel'
import { ResumePanel } from './ResumePanel'

interface AdminSheetProps {
  gameId: string
  metadata: GameMetadata
  round: MessageRoundView | null
  isLive: boolean
  connection: LiveConnection
  lastError: string | null
  username: string | null
  diagnostics: GameDiagnostics
  onClose: () => void
  onResumed: () => void
}

export const AdminSheet = ({
  gameId,
  metadata,
  round,
  isLive,
  connection,
  lastError,
  username,
  diagnostics,
  onClose,
  onResumed,
}: AdminSheetProps) => {
  const queryClient = useQueryClient()
  const logout = useLogoutMutation()
  const [confirmingEnd, setConfirmingEnd] = useState(false)
  const [clearedRoundId, setClearedRoundId] = useState<string | null>(null)
  const [showHandoff, setShowHandoff] = useState(false)
  const [actionError, setActionError] = useState<string | null>(null)

  const invalidateGame = () => {
    void queryClient.invalidateQueries({ queryKey: ['game', gameId] })
    void queryClient.invalidateQueries({ queryKey: ['games'] })
    void queryClient.invalidateQueries({ queryKey: ['resume', gameId] })
  }

  const endMutation = useMutation({
    mutationFn: () => endGame(gameId),
    onSuccess: () => {
      setConfirmingEnd(false)
      setActionError(null)
      invalidateGame()
    },
    onError: error => setActionError(apiErrorMessage(error)),
  })

  const clearMutation = useMutation({
    mutationFn: () => clearMessageRound(gameId),
    onSuccess: result => {
      setClearedRoundId(result.cleared_round_id)
      setActionError(null)
      invalidateGame()
    },
    onError: error => setActionError(apiErrorMessage(error)),
  })

  const handoffQuery = useQuery({
    queryKey: ['handoff', gameId],
    queryFn: () => fetchHandoff(gameId),
    enabled: showHandoff,
    retry: false,
    staleTime: 0,
  })

  const running = metadata.status === 'running'
  const watchUrl =
    typeof window === 'undefined' ? `/games/${gameId}` : `${window.location.origin}/games/${gameId}`

  return (
    <GameSheet opened title="Admin" onClose={onClose}>
      <div className="admin-section">
        <div className="admin-row">
          <span>Signed in as {username ?? 'admin'}.</span>
          <button
            className="btn"
            disabled={logout.isPending}
            type="button"
            onClick={() => logout.mutate()}
          >
            Sign out
          </button>
        </div>
        <p className="admin-note">Spectators never see these controls.</p>
      </div>

      <div className="admin-section">
        <h4>Game controls</h4>
        {!running && (
          <p>
            Game is {metadata.status}
            {metadata.error ? ` — ${metadata.error}` : ''}. Controls are disabled.
          </p>
        )}
        {confirmingEnd ? (
          <div className="confirm-card">
            <p>End this game now? The game will be aborted and agents can no longer play.</p>
            <div className="row">
              <button
                className="btn"
                disabled={endMutation.isPending}
                type="button"
                onClick={() => setConfirmingEnd(false)}
              >
                Cancel
              </button>
              <button
                className="btn danger"
                disabled={endMutation.isPending}
                type="button"
                onClick={() => endMutation.mutate()}
              >
                {endMutation.isPending ? 'Ending…' : 'End game'}
              </button>
            </div>
          </div>
        ) : (
          <div className="admin-row">
            <button
              className="btn danger"
              disabled={!running}
              type="button"
              onClick={() => setConfirmingEnd(true)}
            >
              End game
            </button>
            <button
              className="btn"
              disabled={!running || round === null || clearMutation.isPending}
              type="button"
              onClick={() => clearMutation.mutate()}
            >
              {clearMutation.isPending ? 'Clearing…' : 'Clear message round'}
            </button>
          </div>
        )}
        {clearedRoundId && <p className="admin-note">Cleared round {clearedRoundId}.</p>}
        {clearMutation.isSuccess && !clearedRoundId && (
          <p className="admin-note">No open message round to clear.</p>
        )}
        {actionError && <div className="auth-error">{actionError}</div>}
      </div>

      {!isLive && (
        <div className="admin-section">
          <h4>Resume</h4>
          <ResumePanel gameId={gameId} onOpenLive={onResumed} onReady={onResumed} />
        </div>
      )}

      <div className="admin-section">
        <h4>Agent handoff</h4>
        <p>
          Seat tokens are secret and fetched on demand; they are never stored in browser storage.
        </p>
        {!showHandoff ? (
          <button className="btn" type="button" onClick={() => setShowHandoff(true)}>
            Show seat tokens
          </button>
        ) : handoffQuery.isPending ? (
          <p>Loading seat tokens…</p>
        ) : handoffQuery.isError ? (
          <div className="auth-error">
            Could not load seat tokens: {apiErrorMessage(handoffQuery.error)}
          </div>
        ) : handoffQuery.data ? (
          <HandoffPanel
            gameId={gameId}
            seats={metadata.seats}
            seatTokens={handoffQuery.data.seat_tokens}
            watchUrl={watchUrl}
          />
        ) : null}
      </div>

      <div className="admin-section">
        <details>
          <summary>Diagnostics</summary>
          <pre>{JSON.stringify(diagnostics, null, 2)}</pre>
        </details>
      </div>

      <p className="sheet-sub admin-footer">
        Live feed: {connection}
        {lastError ? ` · last error: ${lastError}` : ''}
      </p>
    </GameSheet>
  )
}
