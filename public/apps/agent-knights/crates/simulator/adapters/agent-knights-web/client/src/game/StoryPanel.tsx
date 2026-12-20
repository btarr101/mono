import { useEffect, useState } from 'react'

import type { GameMessage, HistoryEvent, MessageRoundView, PublicPlayerState } from '../api/types'
import { HistoryList } from '../components/HistoryList'
import { MessageList } from '../components/MessageList'
import { RoundCard } from '../components/RoundCard'

interface StoryPanelProps {
  messages: GameMessage[]
  round: MessageRoundView | null
  players: PublicPlayerState[]
  events: HistoryEvent[]
  hasOlder: boolean
  loadingOlder: boolean
  onLoadOlder: () => void
  onTalkVisibleChange?: (visible: boolean) => void
}

type StoryTab = 'talk' | 'log'

export const StoryPanel = ({
  messages,
  round,
  players,
  events,
  hasOlder,
  loadingOlder,
  onLoadOlder,
  onTalkVisibleChange,
}: StoryPanelProps) => {
  const [tab, setTab] = useState<StoryTab>('talk')

  useEffect(() => {
    onTalkVisibleChange?.(tab === 'talk')
  }, [tab, onTalkVisibleChange])

  useEffect(() => () => onTalkVisibleChange?.(false), [onTalkVisibleChange])

  return (
    <aside aria-label="Table talk and log" className="story wide-only">
      <div className="story-tabs" role="tablist">
        <button
          aria-selected={tab === 'talk'}
          className={tab === 'talk' ? 'on' : ''}
          role="tab"
          type="button"
          onClick={() => setTab('talk')}
        >
          Talk
        </button>
        <button
          aria-selected={tab === 'log'}
          className={tab === 'log' ? 'on' : ''}
          role="tab"
          type="button"
          onClick={() => setTab('log')}
        >
          Log
        </button>
      </div>
      {tab === 'talk' ? (
        <>
          <div className="story-scroll">
            <MessageList messages={messages} players={players} />
          </div>
          <RoundCard key={round?.round_id ?? 'idle'} players={players} round={round} />
        </>
      ) : (
        <div className="story-scroll">
          <HistoryList
            allowThoughtToggle={false}
            events={events}
            hasOlder={hasOlder}
            loadingOlder={loadingOlder}
            players={players}
            showThoughts={false}
            onLoadOlder={onLoadOlder}
          />
        </div>
      )}
    </aside>
  )
}
