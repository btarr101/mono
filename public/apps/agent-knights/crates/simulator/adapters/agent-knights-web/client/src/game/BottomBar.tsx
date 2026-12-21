import { Badge, Box, Stack, Tabs } from '@mantine/core'
import type { ReactElement } from 'react'

export type GameTab = 'table' | 'talk' | 'history'

const TABS: ReadonlyArray<{ tab: GameTab; label: string }> = [
  { tab: 'table', label: 'Table' },
  { tab: 'talk', label: 'Talk' },
  { tab: 'history', label: 'History' },
]

interface BottomBarProps {
  active: GameTab
  unreadCount: number
  onSelect: (tab: GameTab) => void
}

const icons: Record<GameTab, ReactElement> = {
  table: (
    <svg fill="none" stroke="currentColor" strokeWidth="1.8" viewBox="0 0 24 24">
      <rect height="14" rx="3" width="18" x="3" y="5" />
      <path d="M3 11h18M9 11v8" />
    </svg>
  ),
  talk: (
    <svg fill="none" stroke="currentColor" strokeWidth="1.8" viewBox="0 0 24 24">
      <path d="M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v7A2.5 2.5 0 0 1 17.5 16H10l-4.5 3.5V16H6.5A2.5 2.5 0 0 1 4 13.5z" />
    </svg>
  ),
  history: (
    <svg fill="none" stroke="currentColor" strokeWidth="1.8" viewBox="0 0 24 24">
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 2" />
    </svg>
  ),
}

export const BottomBar = ({ active, unreadCount, onSelect }: BottomBarProps) => (
  <Tabs
    className="bottombar"
    hiddenFrom="lg"
    value={active}
    variant="unstyled"
    onChange={value => {
      if (value === 'table' || value === 'talk' || value === 'history') onSelect(value)
    }}
  >
    <Tabs.List aria-label="Game sections" className="bottombar-list">
      {TABS.map(({ tab, label }) => (
        <Tabs.Tab aria-controls={undefined} className="bottombar-tab" key={tab} value={tab}>
          <Stack align="center" gap={2}>
            {icons[tab]}
            <Box component="span">{label}</Box>
            {tab === 'talk' && unreadCount > 0 && (
              <Badge
                circle
                c="var(--mantine-color-dark-9)"
                className="bottombar-badge"
                color="seat3"
                size="xs"
                tt="none"
                variant="filled"
              >
                {unreadCount > 99 ? '99+' : unreadCount}
              </Badge>
            )}
          </Stack>
        </Tabs.Tab>
      ))}
    </Tabs.List>
  </Tabs>
)
