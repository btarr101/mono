import type { MessageRoundTrigger, MessageRoundView, PublicPlayerState } from '../api/types'
import { playerDisplayName } from '../game/game-format'
import { useCountdown } from '../hooks/useCountdown'
import { ProseText } from './ProseText'

interface RoundCardProps {
  round: MessageRoundView | null
  players: PublicPlayerState[]
}

const triggerLabels: Record<MessageRoundTrigger, string> = {
  manual: 'Manual',
  turn_start: 'Turn start',
  round_boundary: 'Round boundary',
  significant_event: 'Significant event',
}

export const RoundCard = ({ round, players }: RoundCardProps) => {
  const countdown = useCountdown(round?.expires_at)

  if (!round) {
    return <div className="round-card round-idle">Board idle</div>
  }

  const remainingSeconds = countdown?.remainingSeconds ?? 0
  const percent = countdown?.percent ?? 0
  const responderName = playerDisplayName(players, round.current_responder)

  return (
    <div className="round-card">
      <div className="round-head">
        <strong>Table talk open</strong>
        <span className="round-timer">{remainingSeconds}s left</span>
      </div>
      <div className="round-detail">
        Waiting on <ProseText players={players} text={responderName} />
      </div>
      <div className="bar">
        <i style={{ width: `${percent}%` }} />
      </div>
      <div className="round-meta">{triggerLabels[round.trigger]} window</div>
    </div>
  )
}
