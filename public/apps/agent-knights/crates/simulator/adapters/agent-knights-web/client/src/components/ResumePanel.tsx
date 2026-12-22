import { Alert, Button, Group, Stack, Text } from '@mantine/core'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'

import { apiErrorMessage } from '../api/client'
import { fetchResumeStatus, startResume } from '../api/games'
import type { ResumePhase } from '../api/types'
import { PhaseProgress, type ProgressPhase } from './PhaseProgress'

interface ResumePanelProps {
  gameId: string
  onReady?: () => void
  onOpenLive?: () => void
}

const phases: ReadonlyArray<ProgressPhase<ResumePhase>> = [
  { phase: 'preparing_setup', label: 'Preparing setup' },
  { phase: 'loading_action_log', label: 'Loading action log' },
  { phase: 'replaying', label: 'Replaying' },
  { phase: 'ready', label: 'Ready' },
]

export const ResumePanel = ({ gameId, onReady, onOpenLive }: ResumePanelProps) => {
  const queryClient = useQueryClient()
  const readyNotifiedGameRef = useRef<string | null>(null)

  const query = useQuery({
    queryKey: ['resume', gameId],
    queryFn: () => fetchResumeStatus(gameId),
    retry: false,
    refetchInterval: result => (result.state.data?.state === 'resuming' ? 500 : false),
  })

  const start = useMutation({
    mutationFn: () => startResume(gameId),
    onSuccess: status => {
      queryClient.setQueryData(['resume', gameId], status)
      void queryClient.invalidateQueries({ queryKey: ['resume', gameId] })
    },
  })

  const status = query.data

  useEffect(() => {
    if (status?.state === 'ready' && readyNotifiedGameRef.current !== gameId) {
      readyNotifiedGameRef.current = gameId
      onReady?.()
    }
  }, [status?.state, gameId, onReady])

  const startError = start.error ? apiErrorMessage(start.error) : null

  if (!status) {
    return (
      <Stack gap="sm">
        <Text c="dimmed" size="sm">
          {query.isLoading
            ? 'Checking resume status…'
            : 'This persisted game is not live yet. Resume it to replay the action log and reopen the table.'}
        </Text>
        <Group gap="sm">
          <Button
            disabled={start.isPending || query.isLoading}
            size="compact-sm"
            variant="filled"
            onClick={() => start.mutate()}
          >
            {start.isPending ? 'Starting…' : 'Resume game'}
          </Button>
        </Group>
        {startError && (
          <Alert color="danger" p="xs" variant="light">
            {startError}
          </Alert>
        )}
      </Stack>
    )
  }

  const failed = status.state === 'failed'

  return (
    <Stack gap="sm">
      <Text c="dimmed" size="sm">
        {status.state === 'ready'
          ? 'Resume complete — the table is live.'
          : failed
            ? 'Resume failed.'
            : `Replaying persisted action log — ${status.replayed_actions} / ${status.total_actions} actions.`}
      </Text>
      <PhaseProgress
        currentPhase={status.phase}
        failed={failed}
        phases={phases}
        progressPercent={status.progress_percent}
      />
      {status.message && (
        <Alert color="danger" p="xs" variant="light">
          {status.message}
        </Alert>
      )}
      {startError && (
        <Alert color="danger" p="xs" variant="light">
          {startError}
        </Alert>
      )}
      <Group gap="xs" mt="xs">
        {failed && (
          <Button
            disabled={start.isPending}
            size="compact-sm"
            variant="default"
            onClick={() => start.mutate()}
          >
            {start.isPending ? 'Retrying…' : 'Retry'}
          </Button>
        )}
        {status.state === 'ready' && onOpenLive && (
          <Button size="compact-sm" variant="filled" onClick={onOpenLive}>
            Open live table
          </Button>
        )}
      </Group>
    </Stack>
  )
}
