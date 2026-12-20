import type { GameMetadata, PublicGameState } from '../api/types'
import { ProseText } from '../components/ProseText'
import type { LiveConnection } from '../hooks/useGameLive'
import { statusLabel, turnLabel } from './game-format'
import { TurnTimer } from './TurnTimer'

interface GameStatusBannerProps {
  publicState: PublicGameState
  metadata: GameMetadata
  activeName: string | null
  priorityName: string | null
  turnStartedAt: number | null
  connection: LiveConnection
  terminal: boolean
  outcomeSeatName: string | null
  outcomeSeatLife: number | undefined
}

export const GameStatusBanner = ({
  publicState,
  metadata,
  activeName,
  priorityName,
  turnStartedAt,
  connection,
  terminal,
  outcomeSeatName,
  outcomeSeatLife,
}: GameStatusBannerProps) => {
  const players = publicState.players
  const outcome = metadata.outcome

  return (
    <>
      <div className="statusbar">
        <strong>{turnLabel(publicState)}</strong>
        {terminal && (
          <>
            <span className="sep">·</span>
            <span>Final</span>
          </>
        )}
        {!terminal && activeName && (
          <>
            <span className="sep">·</span>
            <span>
              <ProseText players={players} text={`${activeName}'s turn`} />
            </span>
            {turnStartedAt !== null && (
              <>
                <span className="sep">·</span>
                <TurnTimer className="turn-timer" prefix="Turn time " startedAt={turnStartedAt} />
              </>
            )}
          </>
        )}
        {!terminal && priorityName && (
          <>
            <span className="sep">·</span>
            <span>
              Priority: <ProseText players={players} text={priorityName} />
            </span>
          </>
        )}
      </div>

      {connection === 'reconnecting' && (
        <div className="reconnect-banner" role="status">
          Reconnecting… showing the last snapshot while the live feed recovers.
        </div>
      )}

      {terminal && (
        <div className="outcome-banner" role="status">
          {outcome?.kind === 'winner' ? (
            <>
              <b>Winner:</b> <ProseText players={players} text={outcomeSeatName ?? ''} /> —{' '}
              {outcome.reason}
              {outcomeSeatLife !== undefined ? ` · final life ${outcomeSeatLife}` : ''}
            </>
          ) : outcome?.kind === 'draw' ? (
            <>
              <b>Draw</b> — {outcome.reason}
            </>
          ) : (
            <>
              <b>{statusLabel(metadata.status)}</b>
              {metadata.error ? ` — ${metadata.error}` : ''}
            </>
          )}
        </div>
      )}
    </>
  )
}
