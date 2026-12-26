import {
  Alert,
  Button,
  Divider,
  Group,
  NumberInput,
  Paper,
  SegmentedControl,
  Select,
  Stack,
  Switch,
  Text,
  Textarea,
} from '@mantine/core'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import type { FormEvent } from 'react'
import { useState } from 'react'

import { apiErrorMessage } from '../api/client'
import { fetchAdminGameSettings, updateAdminGameSettings } from '../api/games'
import type {
  AdminGameSettings,
  SeatAgentSettings,
  TableTalkModeRequest,
  UpdateGameSettingsRequest,
} from '../api/types'
import { parseTableTalkMode, tableTalkModes } from '../game/game-format'

const MIN_TTS_SPEED = 0.25
const MAX_TTS_SPEED = 4
const MAX_STARTUP_PROMPT_CHARS = 2000

interface GameSettingsFormProps {
  gameId: string
  initial: AdminGameSettings
}

const GameSettingsForm = ({ gameId, initial }: GameSettingsFormProps) => {
  const queryClient = useQueryClient()
  const [tableTalk, setTableTalk] = useState<TableTalkModeRequest['table_talk']>(initial.table_talk)
  const [messageTimeout, setMessageTimeout] = useState(String(initial.message_timeout_ms / 1000))
  const [actionTimeout, setActionTimeout] = useState(String(initial.action_timeout_ms / 1000))
  const [ttsEnabled, setTtsEnabled] = useState(initial.tts.enabled)
  const [ttsSpeed, setTtsSpeed] = useState(String(initial.tts.speed))
  const [ttsInstructions, setTtsInstructions] = useState(initial.tts.instructions)
  const [seatAgents, setSeatAgents] = useState<SeatAgentSettings[]>(initial.seat_agents)
  const [error, setError] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)

  const updateSeatAgent = (index: number, patch: Partial<SeatAgentSettings>) => {
    setSeatAgents(previous =>
      previous.map((agent, agentIndex) => (agentIndex === index ? { ...agent, ...patch } : agent)),
    )
  }

  const mutation = useMutation({
    mutationFn: (body: UpdateGameSettingsRequest) => updateAdminGameSettings(gameId, body),
    onSuccess: updated => {
      queryClient.setQueryData(['admin-settings', gameId], updated)
      void queryClient.invalidateQueries({ queryKey: ['game', gameId] })
      setError(null)
      setSaved(true)
    },
    onError: caught => {
      setSaved(false)
      setError(apiErrorMessage(caught))
    },
  })

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setError(null)
    setSaved(false)
    const messageMs = Math.round(Number(messageTimeout) * 1000)
    if (!Number.isFinite(messageMs) || messageMs <= 0) {
      setError('Message timeout must be a positive number of seconds.')
      return
    }
    const actionTimeoutSeconds = actionTimeout.trim() === '' ? Number.NaN : Number(actionTimeout)
    if (!Number.isFinite(actionTimeoutSeconds) || actionTimeoutSeconds < 0) {
      setError('Action timeout must be zero or a positive number of seconds.')
      return
    }
    const speed = Number(ttsSpeed)
    if (ttsEnabled && (!Number.isFinite(speed) || speed < MIN_TTS_SPEED || speed > MAX_TTS_SPEED)) {
      setError(`Voice speed must be between ${MIN_TTS_SPEED} and ${MAX_TTS_SPEED}.`)
      return
    }
    const tts = ttsEnabled
      ? {
          state: 'enabled' as const,
          ...(speed === initial.tts.default_speed ? {} : { speed }),
          ...(ttsInstructions.trim() === initial.tts.default_instructions.trim()
            ? {}
            : { instructions: ttsInstructions }),
        }
      : { state: 'disabled' as const }
    const seatAgentsPayload = seatAgents.map(agent => {
      const prompt = agent.kind === 'integrated' ? (agent.startup_prompt ?? '').trim() : ''
      return prompt ? { kind: agent.kind, startup_prompt: prompt } : { kind: agent.kind }
    })
    mutation.mutate({
      table_talk: tableTalk,
      message_timeout_ms: messageMs,
      action_timeout_ms: Math.round(actionTimeoutSeconds * 1000),
      tts,
      seat_agents: seatAgentsPayload,
    })
  }

  const ttsUnavailable = !initial.tts.available

  return (
    <form onSubmit={submit}>
      <Stack gap="sm">
        <Select
          allowDeselect={false}
          data={tableTalkModes.map(option => ({ value: option.value, label: option.label }))}
          id="admin-table-talk"
          label="Table talk"
          value={tableTalk}
          onChange={value => {
            setSaved(false)
            setTableTalk(parseTableTalkMode(value))
          }}
        />
        <Group grow gap="sm">
          <NumberInput
            clampBehavior="none"
            id="admin-message-timeout"
            label="Message timeout (seconds)"
            min={1}
            value={messageTimeout}
            onChange={value => {
              setSaved(false)
              setMessageTimeout(String(value))
            }}
          />
          <NumberInput
            clampBehavior="none"
            id="admin-action-timeout"
            label="Action timeout (seconds, 0 disables)"
            min={0}
            value={actionTimeout}
            onChange={value => {
              setSaved(false)
              setActionTimeout(String(value))
            }}
          />
        </Group>
        <Text c="dimmed" fz="xs">
          Timeout changes apply to new message rounds and pending decisions.
        </Text>
        <Divider my={4} />
        <Text fw={500} size="sm">
          Seat agents
        </Text>
        <Text c="dimmed" fz="xs">
          External seats are played by connected clients or humans. Integrated seats are played by
          the server agent. Changing a seat or its startup prompt restarts the session for that
          seat.
          {!initial.agents_available &&
            ' Server agent model is not configured, so integrated seats will not run.'}
        </Text>
        {seatAgents.map((agent, index) => (
          <Paper withBorder key={index} p="xs" radius="sm">
            <Stack gap="xs">
              <Group gap="xs" justify="space-between" wrap="nowrap">
                <Text size="sm">Seat {index}</Text>
                <SegmentedControl
                  data={[
                    { value: 'external', label: 'External' },
                    { value: 'integrated', label: 'Integrated' },
                  ]}
                  disabled={!initial.agents_available}
                  id={`admin-seat-agent-kind-${index}`}
                  size="xs"
                  value={agent.kind}
                  onChange={value => {
                    setSaved(false)
                    updateSeatAgent(index, { kind: value as SeatAgentSettings['kind'] })
                  }}
                />
              </Group>
              {agent.kind === 'integrated' && (
                <Textarea
                  autosize
                  description={`${(agent.startup_prompt ?? '').length} / ${MAX_STARTUP_PROMPT_CHARS} characters`}
                  disabled={!initial.agents_available}
                  id={`admin-seat-agent-prompt-${index}`}
                  label="Startup prompt (optional)"
                  maxLength={MAX_STARTUP_PROMPT_CHARS}
                  maxRows={6}
                  minRows={2}
                  placeholder="Persona or strategy notes for this seat"
                  value={agent.startup_prompt ?? ''}
                  onChange={event => {
                    setSaved(false)
                    updateSeatAgent(index, { startup_prompt: event.currentTarget.value })
                  }}
                />
              )}
            </Stack>
          </Paper>
        ))}
        <Divider my={4} />
        <Switch
          checked={ttsEnabled}
          description={
            ttsUnavailable
              ? 'Server text-to-speech is not configured.'
              : 'Generate and play voiced table talk for this game.'
          }
          disabled={ttsUnavailable}
          id="admin-tts-enabled"
          label="Text to speech"
          onChange={event => {
            setSaved(false)
            setTtsEnabled(event.currentTarget.checked)
          }}
        />
        <Group grow gap="sm">
          <NumberInput
            clampBehavior="none"
            decimalScale={2}
            disabled={ttsUnavailable || !ttsEnabled}
            id="admin-tts-speed"
            label="Voice speed"
            max={MAX_TTS_SPEED}
            min={MIN_TTS_SPEED}
            step={0.05}
            value={ttsSpeed}
            onChange={value => {
              setSaved(false)
              setTtsSpeed(String(value))
            }}
          />
        </Group>
        <Textarea
          autosize
          disabled={ttsUnavailable || !ttsEnabled}
          id="admin-tts-instructions"
          label="Voice instructions"
          maxRows={5}
          minRows={2}
          value={ttsInstructions}
          onChange={event => {
            setSaved(false)
            setTtsInstructions(event.currentTarget.value)
          }}
        />
        {error && (
          <Alert color="danger" p="xs" variant="light">
            {error}
          </Alert>
        )}
        <Group gap="xs">
          <Button disabled={mutation.isPending} size="compact-sm" type="submit" variant="filled">
            {mutation.isPending ? 'Saving…' : 'Save settings'}
          </Button>
          {saved && (
            <Text c="dimmed" fz="xs">
              Saved.
            </Text>
          )}
        </Group>
      </Stack>
    </form>
  )
}

export const GameSettingsPanel = ({ gameId }: { gameId: string }) => {
  const settingsQuery = useQuery({
    queryKey: ['admin-settings', gameId],
    queryFn: () => fetchAdminGameSettings(gameId),
    retry: false,
    staleTime: 0,
  })

  if (settingsQuery.isPending) {
    return (
      <Text c="dimmed" size="xs">
        Loading settings…
      </Text>
    )
  }
  if (settingsQuery.isError) {
    return (
      <Alert color="danger" p="xs" variant="light">
        Could not load settings: {apiErrorMessage(settingsQuery.error)}
      </Alert>
    )
  }
  return <GameSettingsForm gameId={gameId} initial={settingsQuery.data} />
}
