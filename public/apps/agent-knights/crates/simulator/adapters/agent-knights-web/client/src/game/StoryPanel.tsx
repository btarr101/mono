import type { GameMessage, HistoryEvent, MessageRoundView, PublicPlayerState } from '../api/types'
import { HistoryList } from '../components/HistoryList'
import { MessageList } from '../components/MessageList'
import { RoundCard } from '../components/RoundCard'

interface StoryPanelProps {
  tab: StoryTab
  onTabChange: (tab: StoryTab) => void
  messages: GameMessage[]
  round: MessageRoundView | null
  players: PublicPlayerState[]
  events: HistoryEvent[]
  hasOlder: boolean
  loadingOlder: boolean
  onLoadOlder: () => void
}

export type StoryTab = 'talk' | 'log'

const STORY_TABS: ReadonlyArray<{ tab: StoryTab; label: string }> = [
  { tab: 'talk', label: 'Talk' },
  { tab: 'log', label: 'Log' },
]

export const StoryPanel = ({
  tab,
  onTabChange,
  messages,
  round,
  players,
  events,
  hasOlder,
  loadingOlder,
  onLoadOlder,
}: StoryPanelProps) => {
  const moveTab = (direction: -1 | 1) => {
    const index = STORY_TABS.findIndex(candidate => candidate.tab === tab)
    const next = STORY_TABS[(index + direction + STORY_TABS.length) % STORY_TABS.length]
    if (next) onTabChange(next.tab)
  }

  return (
    <aside aria-label="Table talk and log" className="story wide-only">
      <div
        aria-label="Table talk and log"
        className="story-tabs"
        role="tablist"
        onKeyDown={event => {
          if (event.key === 'ArrowLeft') {
            event.preventDefault()
            moveTab(-1)
          } else if (event.key === 'ArrowRight') {
            event.preventDefault()
            moveTab(1)
          }
        }}
      >
        {STORY_TABS.map(({ tab: candidate, label }) => (
          <button
            aria-controls={`story-panel-${candidate}`}
            aria-selected={tab === candidate}
            className={tab === candidate ? 'on' : ''}
            id={`story-tab-${candidate}`}
            key={candidate}
            role="tab"
            tabIndex={tab === candidate ? 0 : -1}
            type="button"
            onClick={() => onTabChange(candidate)}
          >
            {label}
          </button>
        ))}
      </div>
      {tab === 'talk' ? (
        <div
          aria-labelledby="story-tab-talk"
          className="story-panel"
          id="story-panel-talk"
          role="tabpanel"
        >
          <div className="story-scroll">
            <MessageList messages={messages} players={players} />
          </div>
          <RoundCard
            key={`${round?.round_id ?? 'idle'}-${round?.expires_at ?? ''}`}
            players={players}
            round={round}
          />
        </div>
      ) : (
        <div
          aria-labelledby="story-tab-log"
          className="story-panel"
          id="story-panel-log"
          role="tabpanel"
        >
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
        </div>
      )}
    </aside>
  )
}
