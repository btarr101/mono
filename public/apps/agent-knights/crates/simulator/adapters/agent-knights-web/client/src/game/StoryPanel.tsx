import { Box, Tabs } from '@mantine/core'

import type { GameMessage, HistoryEvent, MessageRoundView, PublicPlayerState } from '../api/types'
import { HistoryList } from '../components/HistoryList'
import { MessageList } from '../components/MessageList'
import { PanelRailToggleButton, PanelToggleButton } from '../components/PanelToggleButton'
import { RoundCard } from '../components/RoundCard'

interface StoryPanelProps {
  tab: StoryTab
  collapsed: boolean
  onTabChange: (tab: StoryTab) => void
  onToggleCollapsed: () => void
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
  collapsed,
  onTabChange,
  onToggleCollapsed,
  messages,
  round,
  players,
  events,
  hasOlder,
  loadingOlder,
  onLoadOlder,
}: StoryPanelProps) => (
  <Box
    aria-label="Table talk and log"
    className={`story${collapsed ? ' collapsed' : ''}`}
    component="aside"
    visibleFrom="lg"
  >
    {collapsed ? (
      <PanelRailToggleButton
        ariaLabel="Expand talk and log panel"
        label="Talk & Log"
        side="right"
        onToggle={onToggleCollapsed}
      />
    ) : (
      <Tabs
        className="story-tabs-root"
        keepMounted={false}
        value={tab}
        variant="unstyled"
        onChange={value => {
          if (value === 'talk' || value === 'log') onTabChange(value)
        }}
      >
        <div className="panel-head story-head">
          <Tabs.List aria-label="Table talk and log" className="story-tabs">
            {STORY_TABS.map(({ tab: candidate, label }) => (
              <Tabs.Tab className="story-tab" key={candidate} value={candidate}>
                {label}
              </Tabs.Tab>
            ))}
          </Tabs.List>
          <PanelToggleButton
            collapsed={false}
            label="talk and log panel"
            side="right"
            onToggle={onToggleCollapsed}
          />
        </div>
        <Tabs.Panel className="story-panel" value="talk">
          <div className="story-scroll">
            <MessageList messages={messages} players={players} />
          </div>
          <RoundCard
            key={`${round?.round_id ?? 'idle'}-${round?.expires_at ?? ''}`}
            players={players}
            round={round}
          />
        </Tabs.Panel>
        <Tabs.Panel className="story-panel" value="log">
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
        </Tabs.Panel>
      </Tabs>
    )}
  </Box>
)
