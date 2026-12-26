import {
  Alert,
  Avatar,
  Box,
  Button,
  Container,
  Grid,
  Group,
  NumberInput,
  Paper,
  SegmentedControl,
  Select,
  Stack,
  Switch,
  Text,
  Textarea,
  TextInput,
  Title,
} from '@mantine/core'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import type { FormEvent } from 'react'
import { useState } from 'react'
import { Link } from 'react-router'

import { apiErrorMessage } from '../api/client'
import { createGame, fetchCreateStatus } from '../api/games'
import type { CreatePhase, SeatAgentKind, TableTalkModeRequest } from '../api/types'
import { seatAvatar, seatNames } from '../brand'
import { AdminGate } from '../components/AdminGate'
import { HandoffPanel } from '../components/HandoffPanel'
import { PhaseProgress, type ProgressPhase } from '../components/PhaseProgress'
import { createPhaseLabel, parseTableTalkMode, tableTalkModes } from '../game/game-format'

interface SeatDraft {
  playerName: string
  deckInput: string
  deckName: string
  agentKind: SeatAgentKind
  startupPrompt: string
}

const MAX_STARTUP_PROMPT_CHARS = 2000

const initialSeats = (): SeatDraft[] =>
  [0, 1, 2, 3].map(index => ({
    playerName: `Player ${index + 1}`,
    deckInput: '',
    deckName: '',
    agentKind: 'external',
    startupPrompt: '',
  }))

const createPhases: ReadonlyArray<ProgressPhase<CreatePhase>> = (
  ['resolving_decks', 'loading_cards', 'validating_decks', 'starting_engine', 'ready'] as const
).map(phase => ({ phase, label: createPhaseLabel(phase) }))

const PageHead = ({ description, title }: { description: string; title: string }) => (
  <Box mb="md">
    <Title mb={4} order={1} size="h3">
      {title}
    </Title>
    <Text c="dimmed" size="sm">
      {description}
    </Text>
  </Box>
)

const CreateGameForm = () => {
  const queryClient = useQueryClient()

  const [seatCount, setSeatCount] = useState(4)
  const [seats, setSeats] = useState<SeatDraft[]>(initialSeats)
  const [tableTalk, setTableTalk] = useState<TableTalkModeRequest['table_talk']>('round_boundary')
  const [messageTimeout, setMessageTimeout] = useState('30')
  const [actionTimeout, setActionTimeout] = useState('120')
  const [ttsEnabled, setTtsEnabled] = useState(true)
  const [maxTurns, setMaxTurns] = useState('')
  const [baseSeed, setBaseSeed] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [creatingGameId, setCreatingGameId] = useState<string | null>(null)

  const creationQuery = useQuery({
    queryKey: ['creation', creatingGameId],
    queryFn: () => fetchCreateStatus(creatingGameId ?? ''),
    enabled: Boolean(creatingGameId),
    retry: false,
    refetchInterval: result => (result.state.data?.state === 'creating' ? 500 : false),
  })
  const creation = creationQuery.data ?? null

  const updateSeat = (index: number, patch: Partial<SeatDraft>) => {
    setSeats(previous =>
      previous.map((seat, seatIndex) => (seatIndex === index ? { ...seat, ...patch } : seat)),
    )
  }

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setError(null)
    const activeSeats = seats.slice(0, seatCount)
    if (activeSeats.some(seat => seat.deckInput.trim().length === 0)) {
      setError('Every seat needs a deck: paste a Moxfield/Archidekt URL or raw decklist text.')
      return
    }
    if (activeSeats.some(seat => seat.playerName.trim().length === 0)) {
      setError('Every seat needs a player name.')
      return
    }

    const timeoutSeconds = Number(messageTimeout)
    if (!Number.isFinite(timeoutSeconds) || timeoutSeconds <= 0) {
      setError('Message timeout must be a positive number of seconds.')
      return
    }
    const actionTimeoutSeconds = actionTimeout.trim() === '' ? Number.NaN : Number(actionTimeout)
    if (!Number.isFinite(actionTimeoutSeconds) || actionTimeoutSeconds < 0) {
      setError('Action timeout must be zero or a positive number of seconds.')
      return
    }
    const maxTurnsNumber = maxTurns.trim() === '' ? undefined : Number(maxTurns)
    const seedNumber = baseSeed.trim() === '' ? undefined : Number(baseSeed)
    if (
      maxTurns.trim() !== '' &&
      (!Number.isInteger(maxTurnsNumber) || (maxTurnsNumber ?? 0) < 1)
    ) {
      setError('Max turns must be a positive whole number.')
      return
    }
    if (baseSeed.trim() !== '' && (!Number.isInteger(seedNumber) || (seedNumber ?? -1) < 0)) {
      setError('Base seed must be a non-negative whole number.')
      return
    }

    const deckNames = activeSeats.map(seat => seat.deckName.trim())
    const haveDeckNames = deckNames.every(name => name.length > 0)

    setSubmitting(true)
    setError(null)
    try {
      const started = await createGame({
        decks: activeSeats.map(seat => seat.deckInput),
        player_names: activeSeats.map(seat => seat.playerName.trim()),
        deck_names: haveDeckNames ? deckNames : undefined,
        table_talk: tableTalk,
        message_timeout_ms: Math.round(timeoutSeconds * 1000),
        action_timeout_ms: Math.round(actionTimeoutSeconds * 1000),
        tts: ttsEnabled ? { state: 'enabled' } : { state: 'disabled' },
        seat_agents: activeSeats.map(seat => {
          const prompt = seat.agentKind === 'integrated' ? seat.startupPrompt.trim() : ''
          return prompt
            ? { kind: seat.agentKind, startup_prompt: prompt }
            : { kind: seat.agentKind }
        }),
        max_turns: maxTurnsNumber,
        base_seed: seedNumber,
      })
      queryClient.setQueryData(['creation', started.game_id], started)
      setCreatingGameId(started.game_id)
    } catch (caught) {
      setError(apiErrorMessage(caught))
    } finally {
      setSubmitting(false)
    }
  }

  if (creatingGameId) {
    if (creation?.state === 'ready' && creation.metadata && creation.seat_tokens) {
      const watchUrl =
        typeof window === 'undefined'
          ? `/games/${creation.game_id}`
          : `${window.location.origin}/games/${creation.game_id}`
      return (
        <Container pb={64} pt={24} px={16} size={760}>
          <PageHead
            description="Hand the seat tokens to the agents, then open the public table."
            title="Game created"
          />
          <Paper withBorder p="md" radius="md">
            <Stack gap="md">
              <HandoffPanel
                showPrompts
                gameId={creation.game_id}
                seats={creation.metadata.seats}
                seatTokens={creation.seat_tokens}
                watchUrl={watchUrl}
              />
              <Group gap="xs" mt="sm">
                <Button
                  component={Link}
                  size="compact-sm"
                  to={`/games/${creation.game_id}`}
                  variant="filled"
                >
                  Open live table
                </Button>
                <Button size="compact-sm" variant="default" onClick={() => setCreatingGameId(null)}>
                  Create another game
                </Button>
                <Button component={Link} size="compact-sm" to="/" variant="default">
                  Live tables
                </Button>
              </Group>
            </Stack>
          </Paper>
        </Container>
      )
    }

    const queryFailed = creationQuery.isError
    const creationFailed = creation?.state === 'failed'
    const failed = creationFailed || queryFailed
    return (
      <Container pb={64} pt={24} px={16} size={760}>
        <PageHead
          description={
            failed
              ? 'Fix the deck inputs and try again.'
              : 'Resolving decks and loading cards in the background. Progress updates automatically.'
          }
          title={failed ? 'Could not create game' : 'Creating game'}
        />
        <Paper withBorder p="md" radius="md">
          <Stack gap="sm">
            <Text size="sm">
              {failed
                ? 'Creation failed.'
                : `${creation ? (createPhases.find(step => step.phase === creation.phase)?.label ?? 'Starting') : 'Starting'} — ${creation?.progress_percent ?? 0}%`}
            </Text>
            <PhaseProgress
              currentPhase={creation?.phase ?? null}
              failed={failed}
              phases={createPhases}
              progressPercent={creation?.progress_percent ?? 0}
            />
            {queryFailed && (
              <Alert color="danger" p="xs" variant="light">
                {apiErrorMessage(creationQuery.error)}
              </Alert>
            )}
            {creation?.message && (
              <Alert color="danger" p="xs" variant="light">
                {creation.message}
              </Alert>
            )}
            <Group gap="xs" mt="sm">
              {queryFailed && (
                <Button
                  disabled={creationQuery.isFetching}
                  size="compact-sm"
                  variant="default"
                  onClick={() => void creationQuery.refetch()}
                >
                  {creationQuery.isFetching ? 'Retrying…' : 'Retry progress check'}
                </Button>
              )}
              {creationFailed && creation.metadata && creation.seat_tokens && (
                <Button
                  component={Link}
                  size="compact-sm"
                  to={`/games/${creation.game_id}`}
                  variant="filled"
                >
                  Open live table
                </Button>
              )}
              {failed && (
                <Button size="compact-sm" variant="default" onClick={() => setCreatingGameId(null)}>
                  Back to form
                </Button>
              )}
              <Button component={Link} size="compact-sm" to="/" variant="default">
                Live tables
              </Button>
            </Group>
          </Stack>
        </Paper>
      </Container>
    )
  }

  return (
    <Container pb={64} pt={24} px={16} size={760}>
      <PageHead
        description="Seats 2–4. Paste a Moxfield/Archidekt URL or raw decklist text for each seat."
        title="Create game"
      />

      <form onSubmit={event => void submit(event)}>
        <Stack gap="md">
          <Paper withBorder p="md" radius="md">
            <Grid gap="md">
              <Grid.Col span={6}>
                <Text c="dimmed" component="span" display="block" fz="xs" mb={5}>
                  Seats
                </Text>
                <SegmentedControl
                  aria-label="Seat count"
                  data={[2, 3, 4].map(count => ({
                    value: String(count),
                    label: `${count} seats`,
                  }))}
                  value={String(seatCount)}
                  onChange={value => setSeatCount(Number(value))}
                />
              </Grid.Col>
              <Grid.Col span={6}>
                <Select
                  allowDeselect={false}
                  data={tableTalkModes.map(option => ({
                    value: option.value,
                    label: option.label,
                  }))}
                  id="table-talk"
                  label="Table talk"
                  value={tableTalk}
                  onChange={value => setTableTalk(parseTableTalkMode(value))}
                />
              </Grid.Col>
              <Grid.Col span={6}>
                <NumberInput
                  clampBehavior="none"
                  id="message-timeout"
                  label="Message timeout (seconds)"
                  min={1}
                  value={messageTimeout}
                  onChange={value => setMessageTimeout(String(value))}
                />
              </Grid.Col>
              <Grid.Col span={6}>
                <NumberInput
                  clampBehavior="none"
                  id="action-timeout"
                  label="Action timeout (seconds, 0 disables)"
                  min={0}
                  value={actionTimeout}
                  onChange={value => setActionTimeout(String(value))}
                />
              </Grid.Col>
              <Grid.Col span={6}>
                <NumberInput
                  clampBehavior="none"
                  id="max-turns"
                  label="Max turns (optional)"
                  min={1}
                  placeholder="default"
                  value={maxTurns}
                  onChange={value => setMaxTurns(String(value))}
                />
              </Grid.Col>
              <Grid.Col span={6}>
                <NumberInput
                  clampBehavior="none"
                  id="base-seed"
                  label="Base seed (optional)"
                  min={0}
                  placeholder="random"
                  value={baseSeed}
                  onChange={value => setBaseSeed(String(value))}
                />
              </Grid.Col>
              <Grid.Col span={12}>
                <Switch
                  checked={ttsEnabled}
                  description="Generate and play voiced table talk with the server text-to-speech voice."
                  id="tts-enabled"
                  label="Text to speech"
                  onChange={event => setTtsEnabled(event.currentTarget.checked)}
                />
              </Grid.Col>
            </Grid>
          </Paper>

          {seats.slice(0, seatCount).map((seat, index) => (
            <Paper withBorder key={index} p="md" radius="md">
              <Group gap="xs" mb="sm">
                <Avatar alt="" size={28} src={seatAvatar(index)} />
                <Title order={3} size="h6">
                  Seat {index} · {seatNames[index]}
                </Title>
              </Group>
              <Grid gap="md">
                <Grid.Col span={6}>
                  <TextInput
                    id={`player-name-${index}`}
                    label="Player name"
                    value={seat.playerName}
                    onChange={event => updateSeat(index, { playerName: event.target.value })}
                  />
                </Grid.Col>
                <Grid.Col span={6}>
                  <TextInput
                    id={`deck-name-${index}`}
                    label="Deck name (optional)"
                    placeholder="derived from deck"
                    value={seat.deckName}
                    onChange={event => updateSeat(index, { deckName: event.target.value })}
                  />
                </Grid.Col>
                <Grid.Col span={12}>
                  <Textarea
                    ff="monospace"
                    fz="xs"
                    id={`deck-input-${index}`}
                    label="Deck URL or decklist"
                    minRows={4}
                    placeholder="https://www.moxfield.com/decks/… or paste a decklist"
                    value={seat.deckInput}
                    onChange={event => updateSeat(index, { deckInput: event.target.value })}
                  />
                </Grid.Col>
                <Grid.Col span={12}>
                  <Group gap="xs" justify="space-between" wrap="wrap">
                    <Text fw={500} size="sm">
                      Seat agent
                    </Text>
                    <SegmentedControl
                      data={[
                        { value: 'external', label: 'External' },
                        { value: 'integrated', label: 'Integrated' },
                      ]}
                      id={`seat-agent-kind-${index}`}
                      size="xs"
                      value={seat.agentKind}
                      onChange={value => updateSeat(index, { agentKind: value as SeatAgentKind })}
                    />
                  </Group>
                  <Text c="dimmed" fz="xs" mt={4}>
                    External seats are played by connected clients or humans; integrated seats are
                    played by the server agent when its model is configured.
                  </Text>
                </Grid.Col>
                {seat.agentKind === 'integrated' && (
                  <Grid.Col span={12}>
                    <Textarea
                      autosize
                      description={`${seat.startupPrompt.length} / ${MAX_STARTUP_PROMPT_CHARS} characters`}
                      id={`seat-agent-prompt-${index}`}
                      label="Startup prompt (optional)"
                      maxLength={MAX_STARTUP_PROMPT_CHARS}
                      maxRows={6}
                      minRows={2}
                      placeholder="Persona or strategy notes for this seat"
                      value={seat.startupPrompt}
                      onChange={event => updateSeat(index, { startupPrompt: event.target.value })}
                    />
                  </Grid.Col>
                )}
              </Grid>
            </Paper>
          ))}

          {error && (
            <Alert color="danger" p="sm" variant="light">
              {error}
            </Alert>
          )}

          <Group gap="xs" mt="xs">
            <Button disabled={submitting} size="compact-sm" type="submit" variant="filled">
              {submitting ? 'Creating game…' : 'Create game'}
            </Button>
            <Button component={Link} size="compact-sm" to="/" variant="default">
              Cancel
            </Button>
          </Group>
        </Stack>
      </form>
    </Container>
  )
}

export const CreateGamePage = () => (
  <AdminGate>
    <CreateGameForm />
  </AdminGate>
)
