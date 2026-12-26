import {
  Accordion,
  Alert,
  Button,
  Code,
  Divider,
  Group,
  Paper,
  Stack,
  Text,
  Title,
} from '@mantine/core'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'

import { apiErrorMessage } from '../api/client'
import { clearMessageRound, endGame, fetchHandoff } from '../api/games'
import type { GameMetadata, MessageRoundView } from '../api/types'
import type { GameDiagnostics } from '../game/GameDiagnostics'
import { useLogoutMutation } from '../hooks/useAuth'
import type { LiveConnection } from '../hooks/useGameLive'
import { GameSettingsPanel } from './GameSettingsPanel'
import { GameSheet } from './GameSheet'
import { HandoffPanel } from './HandoffPanel'
import { ResumePanel } from './ResumePanel'

interface AdminSheetProps {
  gameId: string
  metadata: GameMetadata
  round: MessageRoundView | null
  isLive: boolean
  connection: LiveConnection
  lastError: string | null
  username: string | null
  diagnostics: GameDiagnostics
  onClose: () => void
  onResumed: () => void
}

export const AdminSheet = ({
  gameId,
  metadata,
  round,
  isLive,
  connection,
  lastError,
  username,
  diagnostics,
  onClose,
  onResumed,
}: AdminSheetProps) => {
  const queryClient = useQueryClient()
  const logout = useLogoutMutation()
  const [confirmingEnd, setConfirmingEnd] = useState(false)
  const [clearedRoundId, setClearedRoundId] = useState<string | null>(null)
  const [showHandoff, setShowHandoff] = useState(false)
  const [actionError, setActionError] = useState<string | null>(null)

  const invalidateGame = () => {
    void queryClient.invalidateQueries({ queryKey: ['game', gameId] })
    void queryClient.invalidateQueries({ queryKey: ['games'] })
    void queryClient.invalidateQueries({ queryKey: ['resume', gameId] })
  }

  const endMutation = useMutation({
    mutationFn: () => endGame(gameId),
    onSuccess: () => {
      setConfirmingEnd(false)
      setActionError(null)
      invalidateGame()
    },
    onError: error => setActionError(apiErrorMessage(error)),
  })

  const clearMutation = useMutation({
    mutationFn: () => clearMessageRound(gameId),
    onSuccess: result => {
      setClearedRoundId(result.cleared_round_id)
      setActionError(null)
      invalidateGame()
    },
    onError: error => setActionError(apiErrorMessage(error)),
  })

  const handoffQuery = useQuery({
    queryKey: ['handoff', gameId],
    queryFn: () => fetchHandoff(gameId),
    enabled: showHandoff,
    retry: false,
    staleTime: 0,
  })

  const running = metadata.status === 'running'
  const watchUrl =
    typeof window === 'undefined' ? `/games/${gameId}` : `${window.location.origin}/games/${gameId}`

  return (
    <GameSheet opened title="Admin" onClose={onClose}>
      <Stack gap="md">
        <Stack gap="xs">
          <Group gap="xs" justify="space-between" wrap="wrap">
            <Text size="sm">Signed in as {username ?? 'admin'}.</Text>
            <Button
              disabled={logout.isPending}
              size="compact-sm"
              variant="default"
              onClick={() => logout.mutate()}
            >
              Sign out
            </Button>
          </Group>
          <Text c="dimmed" fz="xs">
            Spectators never see these controls.
          </Text>
        </Stack>

        <Divider />

        <Stack gap="xs">
          <Title order={4} size="h6">
            Game controls
          </Title>
          {!running && (
            <Text c="dimmed" size="xs">
              Game is {metadata.status}
              {metadata.error ? ` — ${metadata.error}` : ''}. Controls are disabled.
            </Text>
          )}
          {confirmingEnd ? (
            <Paper withBorder maw={360} mx="auto" p="md" radius="md">
              <Text c="dimmed" mb="md" size="xs">
                End this game now? The game will be aborted and agents can no longer play.
              </Text>
              <Group gap="xs" wrap="nowrap">
                <Button
                  disabled={endMutation.isPending}
                  flex={1}
                  size="compact-sm"
                  variant="default"
                  onClick={() => setConfirmingEnd(false)}
                >
                  Cancel
                </Button>
                <Button
                  color="danger"
                  disabled={endMutation.isPending}
                  flex={1}
                  size="compact-sm"
                  variant="outline"
                  onClick={() => endMutation.mutate()}
                >
                  {endMutation.isPending ? 'Ending…' : 'End game'}
                </Button>
              </Group>
            </Paper>
          ) : (
            <Group gap="xs" wrap="wrap">
              <Button
                color="danger"
                disabled={!running}
                size="compact-sm"
                variant="outline"
                onClick={() => setConfirmingEnd(true)}
              >
                End game
              </Button>
              <Button
                disabled={!running || round === null || clearMutation.isPending}
                size="compact-sm"
                variant="default"
                onClick={() => clearMutation.mutate()}
              >
                {clearMutation.isPending ? 'Clearing…' : 'Clear message round'}
              </Button>
            </Group>
          )}
          {clearedRoundId && (
            <Text c="dimmed" fz="xs">
              Cleared round {clearedRoundId}.
            </Text>
          )}
          {clearMutation.isSuccess && !clearedRoundId && (
            <Text c="dimmed" fz="xs">
              No open message round to clear.
            </Text>
          )}
          {actionError && (
            <Alert color="danger" p="xs" variant="light">
              {actionError}
            </Alert>
          )}
        </Stack>

        {!isLive && (
          <>
            <Divider />
            <Stack gap="xs">
              <Title order={4} size="h6">
                Resume
              </Title>
              <ResumePanel gameId={gameId} onOpenLive={onResumed} onReady={onResumed} />
            </Stack>
          </>
        )}

        <Divider />

        <Stack gap="xs">
          <Title order={4} size="h6">
            Game settings
          </Title>
          {running && isLive ? (
            <GameSettingsPanel gameId={gameId} />
          ) : (
            <Text c="dimmed" size="xs">
              Settings are editable while the game is live and running.
            </Text>
          )}
        </Stack>

        <Divider />

        <Stack gap="xs">
          <Title order={4} size="h6">
            Agent handoff
          </Title>
          <Text c="dimmed" size="xs">
            Seat tokens are secret and fetched on demand; they are never stored in browser storage.
          </Text>
          {!showHandoff ? (
            <Button size="compact-sm" variant="default" onClick={() => setShowHandoff(true)}>
              Show seat tokens
            </Button>
          ) : handoffQuery.isPending ? (
            <Text c="dimmed" size="xs">
              Loading seat tokens…
            </Text>
          ) : handoffQuery.isError ? (
            <Alert color="danger" p="xs" variant="light">
              Could not load seat tokens: {apiErrorMessage(handoffQuery.error)}
            </Alert>
          ) : handoffQuery.data ? (
            <HandoffPanel
              gameId={gameId}
              seats={metadata.seats}
              seatTokens={handoffQuery.data.seat_tokens}
              watchUrl={watchUrl}
            />
          ) : null}
        </Stack>

        <Divider />

        <Accordion radius="sm" variant="contained">
          <Accordion.Item value="diagnostics">
            <Accordion.Control>Diagnostics</Accordion.Control>
            <Accordion.Panel>
              <Code block fz={11}>
                {JSON.stringify(diagnostics, null, 2)}
              </Code>
            </Accordion.Panel>
          </Accordion.Item>
        </Accordion>

        <Text c="dimmed" fz="xs">
          Live feed: {connection}
          {lastError ? ` · last error: ${lastError}` : ''}
        </Text>
      </Stack>
    </GameSheet>
  )
}
