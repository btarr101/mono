import { Avatar, Badge, Box, Group, Stack, Text, UnstyledButton } from '@mantine/core'
import type { CSSProperties } from 'react'

import type { FullPlayerHiddenState, PublicPlayerState } from '../api/types'
import { seatAvatar, seatColorVar } from '../brand'
import { PanelRailToggleButton, PanelToggleButton } from '../components/PanelToggleButton'
import { summarizeSeats } from './seatSummaries'
import { TurnTimer } from './TurnTimer'

interface SeatRailProps {
  players: PublicPlayerState[]
  hiddenBySeat: Map<number, FullPlayerHiddenState>
  activeSeat: number | null
  pendingSeat: number | null
  turnStartedAt: number | null
  collapsed: boolean
  onOpenThoughts: (seat: number) => void
  onToggleCollapsed: () => void
}

export const SeatRail = ({
  players,
  hiddenBySeat,
  activeSeat,
  pendingSeat,
  turnStartedAt,
  collapsed,
  onOpenThoughts,
  onToggleCollapsed,
}: SeatRailProps) => {
  const summaries = summarizeSeats(players, hiddenBySeat, activeSeat, pendingSeat)
  return (
    <Box
      aria-label="Seats"
      className={`seat-rail${collapsed ? ' collapsed' : ''}`}
      component="aside"
      mah="100%"
      mih={0}
      miw={0}
      visibleFrom="lg"
    >
      {collapsed ? (
        <PanelRailToggleButton
          ariaLabel="Expand seats panel"
          label="Seats"
          side="left"
          onToggle={onToggleCollapsed}
        />
      ) : (
        <>
          <div className="panel-head">
            <Text c="dimmed" fw={700} fz={11} lts="0.08em" tt="uppercase">
              Seats
            </Text>
            <PanelToggleButton
              collapsed={false}
              label="seats panel"
              side="left"
              onToggle={onToggleCollapsed}
            />
          </div>
          <Stack className="seat-rail-list" gap={4} mah="100%" mih={0} miw={0}>
            {summaries.map(summary => {
              const { player, tone, hand, library, graveyard, isActive, isThinking } = summary
              const dimmed = player.eliminated ? 0.55 : 1
              return (
                <UnstyledButton
                  aria-label={`${player.player_name}'s thoughts`}
                  className="seat-rail-card"
                  data-active={isActive || undefined}
                  data-eliminated={player.eliminated || undefined}
                  key={player.seat}
                  p="xs"
                  style={{ '--accent': seatColorVar(player.seat) } as CSSProperties}
                  title={`View ${player.player_name}'s thoughts`}
                  type="button"
                  onClick={() => onOpenThoughts(player.seat)}
                >
                  <Group gap="xs" wrap="nowrap">
                    <Avatar alt="" opacity={dimmed} size={44} src={seatAvatar(player.seat)} />
                    <Box flex={1} miw={0} opacity={dimmed}>
                      <Text truncate className={`pn pn-${tone}`} fw={600} size="sm">
                        {player.player_name}
                      </Text>
                      <Text c="dimmed" lh={1.35} size="xs">
                        hand {hand} · lib {library} · gy {graveyard}
                        {isThinking ? ' · thinking…' : ''}
                      </Text>
                    </Box>
                    <Stack align="flex-end" gap={1}>
                      {player.eliminated && (
                        <Badge color="danger" size="xs" tt="uppercase" variant="outline">
                          Defeated
                        </Badge>
                      )}
                      <Text
                        c={isActive ? 'var(--mantine-color-accent-3)' : undefined}
                        fw={700}
                        fz={16}
                        opacity={dimmed}
                        style={{ fontVariantNumeric: 'tabular-nums' }}
                      >
                        {player.life}
                      </Text>
                      {isActive && turnStartedAt !== null && (
                        <TurnTimer
                          color="var(--mantine-color-accent-3)"
                          size={10}
                          startedAt={turnStartedAt}
                        />
                      )}
                    </Stack>
                  </Group>
                </UnstyledButton>
              )
            })}
          </Stack>
        </>
      )}
    </Box>
  )
}
