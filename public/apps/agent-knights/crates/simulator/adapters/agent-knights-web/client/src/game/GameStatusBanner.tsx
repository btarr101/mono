import { Alert, Flex, Paper, Text } from '@mantine/core'

import type { GameMetadata, PublicGameState } from '../api/types'
import { ProseText } from '../components/ProseText'
import type { LiveConnection } from '../hooks/useGameLive'
import { statusLabel, turnLabel } from './game-format'
import { TurnTimer } from './TurnTimer'

interface GameStatusBannerProps {
  publicState: PublicGameState
  metadata: GameMetadata
  activeName: string | null
  priorityName: string | null
  turnStartedAt: number | null
  connection: LiveConnection
  terminal: boolean
  outcomeSeatName: string | null
  outcomeSeatLife: number | undefined
}

export const GameStatusBanner = ({
  publicState,
  metadata,
  activeName,
  priorityName,
  turnStartedAt,
  connection,
  terminal,
  outcomeSeatName,
  outcomeSeatLife,
}: GameStatusBannerProps) => {
  const players = publicState.players
  const outcome = metadata.outcome

  return (
    <>
      <Flex
        align="center"
        c="var(--mantine-color-dark-3)"
        className="statusbar"
        columnGap={8}
        flex="none"
        fz="xs"
        pb={12}
        px="md"
        rowGap={2}
        wrap="wrap"
      >
        <Text c="var(--mantine-color-dark-0)" component="strong" fw={600}>
          {turnLabel(publicState)}
        </Text>
        {terminal && (
          <>
            <Text c="var(--mantine-color-dark-5)" component="span">
              ·
            </Text>
            <Text component="span">Final</Text>
          </>
        )}
        {!terminal && activeName && (
          <>
            <Text c="var(--mantine-color-dark-5)" component="span">
              ·
            </Text>
            <Text component="span">
              <ProseText players={players} text={`${activeName}'s turn`} />
            </Text>
            {turnStartedAt !== null && (
              <>
                <Text c="var(--mantine-color-dark-5)" component="span">
                  ·
                </Text>
                <TurnTimer prefix="Turn time " startedAt={turnStartedAt} />
              </>
            )}
          </>
        )}
        {!terminal && priorityName && (
          <>
            <Text c="var(--mantine-color-dark-5)" component="span">
              ·
            </Text>
            <Text component="span">
              Priority: <ProseText players={players} text={priorityName} />
            </Text>
          </>
        )}
      </Flex>

      {connection === 'reconnecting' && (
        <Alert color="seat0" flex="none" mb="sm" mx="md" p="xs" role="status" variant="light">
          Reconnecting… showing the last snapshot while the live feed recovers.
        </Alert>
      )}

      {terminal && (
        <Paper withBorder flex="none" mb="sm" mx="md" p="sm" radius="md" role="status">
          <Text c="dimmed" fz="xs">
            {outcome?.kind === 'winner' ? (
              <>
                <Text c="var(--mantine-color-dark-0)" component="b" fw={700}>
                  Winner:
                </Text>{' '}
                <ProseText players={players} text={outcomeSeatName ?? ''} /> — {outcome.reason}
                {outcomeSeatLife !== undefined ? ` · final life ${outcomeSeatLife}` : ''}
              </>
            ) : outcome?.kind === 'draw' ? (
              <>
                <Text c="var(--mantine-color-dark-0)" component="b" fw={700}>
                  Draw
                </Text>{' '}
                — {outcome.reason}
              </>
            ) : (
              <>
                <Text c="var(--mantine-color-dark-0)" component="b" fw={700}>
                  {statusLabel(metadata.status)}
                </Text>
                {metadata.error ? ` — ${metadata.error}` : ''}
              </>
            )}
          </Text>
        </Paper>
      )}
    </>
  )
}
