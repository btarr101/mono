import type { GameMessage, PublicPlayerState } from '../api/types'
import { seatAvatar } from '../brand'
import { formatClock, phaseLabel } from '../game/game-format'
import { ProseText } from './ProseText'

interface MessageListProps {
  messages: GameMessage[]
  players: PublicPlayerState[]
  emptyText?: string
}

export const MessageList = ({
  messages,
  players,
  emptyText = 'No table talk yet.',
}: MessageListProps) => {
  if (messages.length === 0) {
    return <p className="muted-empty">{emptyText}</p>
  }

  const ordered = messages.slice().sort((left, right) => right.message_id - left.message_id)

  return (
    <div aria-live="polite" aria-relevant="additions" className="messages">
      {ordered.map(message => (
        <div className={`msg msg-seat-${message.seat % 4}`} key={message.message_id}>
          <img alt="" src={seatAvatar(message.seat)} />
          <div className="body">
            <div className="meta">
              <b className={`pn pn-${message.seat % 4}`}>{message.player_name}</b>
              <span>
                Round {message.round} · Turn {message.turn} · {phaseLabel(message.phase)} ·{' '}
                {formatClock(message.created_at)}
              </span>
            </div>
            <p>
              <ProseText players={players} text={message.text} />
            </p>
          </div>
        </div>
      ))}
    </div>
  )
}
