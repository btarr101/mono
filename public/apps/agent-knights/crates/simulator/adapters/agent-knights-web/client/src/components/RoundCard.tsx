import { useEffect, useState } from 'react'

import type { MessageRoundTrigger, MessageRoundView, PublicPlayerState } from '../api/types'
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
  const active = round !== null
  const [now, setNow] = useState(() => Date.now())
  const [maxMs] = useState(() => {
    if (!round) return 1000
    const ms = new Date(round.expires_at).getTime() - Date.now()
    return Number.isFinite(ms) ? Math.max(ms, 1000) : 1000
  })

  useEffect(() => {
    if (!active) return
    const timer = window.setInterval(() => setNow(Date.now()), 500)
    return () => window.clearInterval(timer)
  }, [active])

  if (!round) {
    return <div className="round-card">Board idle</div>
  }

  const expiresAt = new Date(round.expires_at).getTime()
  const remainingMs = Number.isFinite(expiresAt) ? Math.max(0, expiresAt - now) : 0
  const percent = Math.min(100, Math.max(0, (remainingMs / maxMs) * 100))
  const remainingSeconds = Math.ceil(remainingMs / 1000)
  const responder = players.find(player => player.seat === round.current_responder)
  const responderName = responder?.player_name ?? `seat ${round.current_responder}`

  return (
    <div className="round-card">
      Round open · <ProseText players={players} text={responderName} /> · {remainingSeconds}s left
      <div className="bar">
        <i style={{ width: `${percent}%` }} />
      </div>
      <div className="round-meta">
        Trigger: {triggerLabels[round.trigger]} · last message {round.last_message_id ?? '—'}
      </div>
    </div>
  )
}
