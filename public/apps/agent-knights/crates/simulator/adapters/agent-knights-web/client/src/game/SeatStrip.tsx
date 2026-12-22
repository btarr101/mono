import { Avatar, Badge, Box, Group, Text, UnstyledButton } from '@mantine/core'

import type { FullPlayerHiddenState, PublicPlayerState } from '../api/types'
import { seatAvatar } from '../brand'
import { summarizeSeats } from './seatSummaries'

interface SeatStripProps {
  players: PublicPlayerState[]
  hiddenBySeat: Map<number, FullPlayerHiddenState>
  activeSeat: number | null
  pendingSeat: number | null
  onOpenThoughts: (seat: number) => void
}

export const SeatStrip = ({
  players,
  hiddenBySeat,
  activeSeat,
  pendingSeat,
  onOpenThoughts,
}: SeatStripProps) => {
  const summaries = summarizeSeats(players, hiddenBySeat, activeSeat, pendingSeat)
  return (
    <Group aria-label="Seats" className="seat-strip" gap="xs" hiddenFrom="lg" pb={10} wrap="nowrap">
      {summaries.map(summary => {
        const { player, tone, hand, library, graveyard, isActive, isThinking } = summary
        const dimmed = player.eliminated ? 0.55 : 1
        return (
          <UnstyledButton
            aria-label={`${player.player_name}'s thoughts`}
            bd={isActive ? '1px solid var(--mantine-color-accent-3)' : '1px solid transparent'}
            bdrs="xl"
            bg="var(--mantine-color-dark-7)"
            key={player.seat}
            mih={44}
            pl={4}
            pr={10}
            py={4}
            title={`View ${player.player_name}'s thoughts`}
            type="button"
            onClick={() => onOpenThoughts(player.seat)}
          >
            <Group gap={6} wrap="nowrap">
              <Avatar alt="" opacity={dimmed} size={34} src={seatAvatar(player.seat)} />
              <Text className={`pn pn-${tone}`} fw={600} opacity={dimmed} size="sm">
                {player.player_name}
              </Text>
              <Text
                c={isActive ? 'var(--mantine-color-dark-0)' : 'var(--mantine-color-dark-3)'}
                opacity={dimmed}
                size="sm"
                style={{ fontVariantNumeric: 'tabular-nums' }}
              >
                {player.life}
              </Text>
              {player.eliminated && (
                <Badge color="danger" size="xs" tt="uppercase" variant="outline">
                  Defeated
                </Badge>
              )}
              {isThinking && (
                <Box aria-hidden className="dots">
                  <i />
                  <i />
                  <i />
                </Box>
              )}
              <Text c="dimmed" display={{ base: 'none', sm: 'inline' }} fz={11}>
                hand {hand} · lib {library} · gy {graveyard}
              </Text>
            </Group>
          </UnstyledButton>
        )
      })}
    </Group>
  )
}
