import { Group, Paper, Progress, Text } from '@mantine/core'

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
    return (
      <Paper withBorder mt="auto" p="sm" radius="md">
        <Text c="dimmed" size="sm">
          Board idle
        </Text>
      </Paper>
    )
  }

  const remainingSeconds = countdown?.remainingSeconds ?? 0
  const percent = countdown?.percent ?? 0
  const responderName = playerDisplayName(players, round.current_responder)

  return (
    <Paper withBorder mt="auto" p="sm" radius="md">
      <Group align="baseline" gap="xs" justify="space-between">
        <Text c="var(--mantine-color-dark-0)" fw={600} size="sm">
          Table talk open
        </Text>
        <Text
          c="var(--mantine-color-dark-0)"
          fw={600}
          size="xs"
          style={{ fontVariantNumeric: 'tabular-nums' }}
        >
          {remainingSeconds}s left
        </Text>
      </Group>
      <Text c="dimmed" mt={4} size="xs">
        Waiting on <ProseText players={players} text={responderName} />
      </Text>
      <Progress color="seat0" mt="sm" size={3} transitionDuration={900} value={percent} />
      <Text c="dimmed" mt={6} size="xs">
        {triggerLabels[round.trigger]} window
      </Text>
    </Paper>
  )
}
