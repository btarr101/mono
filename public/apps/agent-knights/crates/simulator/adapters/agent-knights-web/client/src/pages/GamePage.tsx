import { Button, Container, Group, Paper, Stack, Text, Title, useMatches } from '@mantine/core'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback, useMemo, useState } from 'react'
import { Link, useParams } from 'react-router'

import { apiErrorMessage } from '../api/client'
import { fetchGameMetadata, watchGame } from '../api/games'
import type { GameObjectView, GameStatus } from '../api/types'
import { NarrationProvider } from '../audio/NarrationProvider'
import { AdminLoginModal } from '../components/AdminLoginModal'
import { AdminSheet } from '../components/AdminSheet'
import { ResumePanel } from '../components/ResumePanel'
import type { PileKind } from '../components/ZonePile'
import { BottomBar, type GameTab } from '../game/BottomBar'
import { activeSeatName, prioritySeatName, statusLabel } from '../game/game-format'
import {
  buildHiddenBySeat,
  buildObjectsById,
  type GameSheetState,
  gameTabForSheet,
  resolveGameState,
} from '../game/game-state'
import type { GameDiagnostics } from '../game/GameDiagnostics'
import { GameNotice, GamePageShell } from '../game/GamePageShell'
import { GameSheets } from '../game/GameSheets'
import { GameStatusBanner } from '../game/GameStatusBanner'
import { GameTable } from '../game/GameTable'
import { SeatRail } from '../game/SeatRail'
import { SeatStrip } from '../game/SeatStrip'
import { StoryPanel, type StoryTab } from '../game/StoryPanel'
import { useAuthMe } from '../hooks/useAuth'
import { useGameHistory } from '../hooks/useGameHistory'
import { useGameLive } from '../hooks/useGameLive'
import { thoughtsFromHistory, useThoughtBubbles } from '../hooks/useThoughts'

export const GamePage = () => {
  const { gameId } = useParams()
  const queryClient = useQueryClient()
  const authQuery = useAuthMe()
  const isAdmin = authQuery.data?.admin ?? false
  const adminUsername = authQuery.data?.username ?? null
  const isWide = useMatches({ base: false, lg: true })

  const [loginOpen, setLoginOpen] = useState(false)
  const [thoughtsVisible, setThoughtsVisible] = useState(true)
  const [sheet, setSheet] = useState<GameSheetState>(null)
  const [talkSeenThrough, setTalkSeenThrough] = useState(0)
  const [storyTab, setStoryTab] = useState<StoryTab>('talk')
  const [seatRailCollapsed, setSeatRailCollapsed] = useState(false)
  const [storyCollapsed, setStoryCollapsed] = useState(false)

  const watchQuery = useQuery({
    queryKey: ['game', gameId, 'watch'],
    queryFn: () => watchGame(gameId ?? ''),
    enabled: Boolean(gameId),
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  })
  const watchReady = watchQuery.isSuccess

  const metadataQuery = useQuery({
    queryKey: ['game', gameId, 'metadata'],
    queryFn: () => fetchGameMetadata(gameId ?? ''),
    enabled: Boolean(gameId) && watchReady,
    retry: false,
  })

  const metadataLive = metadataQuery.data?.live ?? false
  const enabledLive = Boolean(gameId) && watchReady && metadataLive
  const live = useGameLive(gameId ?? '', enabledLive)
  const history = useGameHistory(gameId ?? '', enabledLive)

  const metadata = live.snapshot?.metadata ?? metadataQuery.data ?? null
  const resolved = useMemo(() => resolveGameState(live.snapshot?.state), [live.snapshot?.state])
  const publicState = resolved?.publicState ?? null
  const fullState = resolved?.fullState ?? null
  const pendingAction = resolved?.pendingAction ?? null
  const messages = live.snapshot?.messages.messages ?? []
  const round = live.snapshot?.messages.round ?? null

  const turnStartedAt = useMemo(() => {
    if (!publicState) return null
    const first = history.events.find(
      event =>
        event.payload.type === 'game' &&
        event.payload.round === publicState.round &&
        event.payload.turn === publicState.turn,
    )
    if (!first) return null
    const time = Date.parse(first.occurred_at.replace(/(\.\d{3})\d+/, '$1'))
    return Number.isFinite(time) ? time : null
  }, [history.events, publicState])

  const thoughts = useMemo(() => thoughtsFromHistory(history.events), [history.events])
  const {
    bubbles,
    pause,
    dismiss: dismissThoughtBubble,
  } = useThoughtBubbles(thoughts, thoughtsVisible && enabledLive && history.loaded, gameId)

  const hiddenBySeat = useMemo(() => buildHiddenBySeat(fullState), [fullState])
  const objectsById = useMemo(
    () => buildObjectsById(publicState, fullState),
    [publicState, fullState],
  )
  const objectNames = useMemo(() => {
    const names = new Map<number, string>()
    for (const [objectId, card] of objectsById) names.set(objectId, card.name)
    return names
  }, [objectsById])

  const maxMessageId = messages.reduce((max, message) => Math.max(max, message.message_id), 0)
  const talkSheetOpen = sheet?.kind === 'talk'
  const storyTalkVisible = isWide && !storyCollapsed && storyTab === 'talk'
  const talkCurrentlyVisible = talkSheetOpen || storyTalkVisible
  const effectiveSeenThrough = talkCurrentlyVisible
    ? Math.max(talkSeenThrough, maxMessageId)
    : talkSeenThrough
  const unreadCount = messages.filter(message => message.message_id > effectiveSeenThrough).length

  const markTalkSeen = useCallback(() => {
    setTalkSeenThrough(previous => Math.max(previous, maxMessageId))
  }, [maxMessageId])

  const closeSheet = useCallback(() => {
    if (sheet?.kind === 'talk') markTalkSeen()
    setSheet(null)
  }, [markTalkSeen, sheet?.kind])
  const openThoughts = useCallback((seat?: number | null) => {
    setSheet({ kind: 'thoughts', seat: seat ?? null })
  }, [])
  const openCard = useCallback((card: GameObjectView, count?: number) => {
    setSheet({ kind: 'card', objectId: card.object_id, count })
  }, [])
  const openZone = useCallback((seat: number, zone: PileKind | 'hand') => {
    setSheet({ kind: 'zone', seat, zone })
  }, [])
  const loadOlderHistory = history.loadOlder
  const loadOlder = useCallback(() => {
    void loadOlderHistory()
  }, [loadOlderHistory])

  const handleStoryTabChange = (next: StoryTab) => {
    if (next === 'talk' || storyTab === 'talk') markTalkSeen()
    setStoryTab(next)
  }
  const toggleStoryPanel = () => {
    if (!storyCollapsed && storyTab === 'talk') markTalkSeen()
    setStoryCollapsed(value => !value)
  }
  const handleAdminClick = () => {
    if (isAdmin) {
      setSheet({ kind: 'admin' })
    } else {
      setLoginOpen(true)
    }
  }
  const reconnectLive = live.reconnect
  const handleResumed = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ['game', gameId, 'metadata'] })
    reconnectLive()
  }, [gameId, queryClient, reconnectLive])

  const selectTab = (tab: GameTab) => {
    markTalkSeen()
    switch (tab) {
      case 'table':
        setSheet(null)
        break
      case 'talk':
        setSheet({ kind: 'talk' })
        break
      case 'history':
        setSheet({ kind: 'history' })
        break
      default: {
        const exhaustive: never = tab
        return exhaustive
      }
    }
  }

  const shellStatus: GameStatus = metadata?.status ?? 'running'
  const toggleThoughts = () => setThoughtsVisible(value => !value)

  if (!gameId) {
    return (
      <GamePageShell
        status="running"
        thoughtsVisible={thoughtsVisible}
        onAdminClick={handleAdminClick}
        onToggleThoughts={toggleThoughts}
      >
        <GameNotice message="No game id was provided." title="Game unavailable" />
      </GamePageShell>
    )
  }

  if (watchQuery.isPending || (metadataQuery.isLoading && !metadata && !live.snapshot)) {
    return (
      <GamePageShell
        status="running"
        thoughtsVisible={thoughtsVisible}
        onAdminClick={handleAdminClick}
        onToggleThoughts={toggleThoughts}
      >
        <Container pt={24} px={16} size={860}>
          <Text c="dimmed" size="sm">
            Loading game…
          </Text>
        </Container>
      </GamePageShell>
    )
  }

  if (watchQuery.isError || metadataQuery.isError) {
    const message =
      (watchQuery.error ? apiErrorMessage(watchQuery.error) : null) ??
      (metadataQuery.error ? apiErrorMessage(metadataQuery.error) : null) ??
      'The game could not be loaded.'
    return (
      <GamePageShell
        status={shellStatus}
        thoughtsVisible={thoughtsVisible}
        onAdminClick={handleAdminClick}
        onToggleThoughts={toggleThoughts}
      >
        <GameNotice message={message} title="Game not found" />
      </GamePageShell>
    )
  }

  if (!metadata) {
    return (
      <GamePageShell
        status="running"
        thoughtsVisible={thoughtsVisible}
        onAdminClick={handleAdminClick}
        onToggleThoughts={toggleThoughts}
      >
        <GameNotice message="The requested game does not exist." title="Game not found" />
      </GamePageShell>
    )
  }

  const notLive = !metadataLive && !live.snapshot
  const notLiveOutcome = metadata.outcome
  const notLiveWinnerSeat = notLiveOutcome?.kind === 'winner' ? notLiveOutcome.seat : null
  const notLiveWinnerName =
    notLiveWinnerSeat === null
      ? null
      : (metadata.seats.find(seat => seat.seat === notLiveWinnerSeat)?.player_name ??
        `seat ${notLiveWinnerSeat}`)
  const notLiveWinnerLife =
    notLiveWinnerSeat === null
      ? undefined
      : metadataQuery.data?.seat_lives?.find(entry => entry.seat === notLiveWinnerSeat)?.life

  if (notLive) {
    const diagnostics: GameDiagnostics = {
      metadata,
      live: null,
      pending_action_id: null,
      last_error: live.error ?? history.error ?? null,
    }
    return (
      <GamePageShell
        status={metadata.status}
        thoughtsVisible={thoughtsVisible}
        onAdminClick={handleAdminClick}
        onToggleThoughts={toggleThoughts}
      >
        <Container pb={64} pt={24} px={16} size={860}>
          <Paper withBorder maw={520} mt="md" p="lg" radius="lg">
            <Stack gap="sm">
              <Title order={2} size="h4">
                {metadata.status === 'running'
                  ? 'This game is not live'
                  : `Game ${statusLabel(metadata.status).toLowerCase()}`}
              </Title>
              {metadata.status === 'running' ? (
                <Text c="dimmed" size="sm">
                  The persisted action log can be replayed by an admin to reopen the table.
                </Text>
              ) : notLiveOutcome?.kind === 'winner' ? (
                <Text c="dimmed" size="sm">
                  <Text c="var(--mantine-color-dark-0)" component="b" fw={700}>
                    Winner:
                  </Text>{' '}
                  {notLiveWinnerName}
                  {notLiveOutcome.reason ? ` — ${notLiveOutcome.reason}` : ''}
                  {notLiveWinnerLife !== undefined ? ` · final life ${notLiveWinnerLife}` : ''}
                </Text>
              ) : notLiveOutcome?.kind === 'draw' ? (
                <Text c="dimmed" size="sm">
                  <Text c="var(--mantine-color-dark-0)" component="b" fw={700}>
                    Draw
                  </Text>{' '}
                  — {notLiveOutcome.reason}
                </Text>
              ) : (
                <Text c="dimmed" size="sm">
                  {metadata.error ?? 'This game has ended.'}
                </Text>
              )}
              {isAdmin ? (
                <ResumePanel gameId={gameId} onOpenLive={handleResumed} onReady={handleResumed} />
              ) : (
                <Text c="dimmed" size="sm">
                  An admin can resume this persisted game.
                </Text>
              )}
              <Group gap="sm" mt="xs">
                <Button component={Link} to="/" variant="default">
                  ← Live tables
                </Button>
              </Group>
            </Stack>
          </Paper>
        </Container>
        {sheet?.kind === 'admin' && (
          <AdminSheet
            connection={live.connection}
            diagnostics={diagnostics}
            gameId={gameId}
            isLive={false}
            lastError={live.error ?? history.error}
            metadata={metadata}
            round={null}
            username={adminUsername}
            onClose={closeSheet}
            onResumed={handleResumed}
          />
        )}
        <AdminLoginModal
          opened={loginOpen}
          onClose={() => setLoginOpen(false)}
          onSuccess={() => setLoginOpen(false)}
        />
      </GamePageShell>
    )
  }

  if (!publicState) {
    return (
      <GamePageShell
        status={metadata.status}
        thoughtsVisible={thoughtsVisible}
        onAdminClick={handleAdminClick}
        onToggleThoughts={toggleThoughts}
      >
        <Container pt={24} px={16} size={860}>
          <Text c="dimmed" size="sm">
            Loading live table…
          </Text>
        </Container>
      </GamePageShell>
    )
  }

  const players = publicState.players
  const activeName = activeSeatName(publicState)
  const priorityName = prioritySeatName(publicState)
  const pendingSeat = pendingAction?.seat ?? metadata.pending_seat
  const diagnostics: GameDiagnostics = {
    metadata,
    live: {
      connection: live.connection,
      viewer: live.snapshot?.state.view ?? null,
      messages: messages.length,
      history_events: history.events.length,
    },
    pending_action_id: pendingAction?.action_id ?? null,
    last_error: live.error ?? history.error ?? null,
  }
  const outcome = metadata.outcome
  const outcomeSeatName =
    outcome?.kind === 'winner'
      ? (players.find(player => player.seat === outcome.seat)?.player_name ??
        `seat ${outcome.seat}`)
      : null
  const outcomeSeatLife =
    outcome?.kind === 'winner'
      ? players.find(player => player.seat === outcome.seat)?.life
      : undefined

  const gameStatus: GameStatus = publicState.status
  const terminal = gameStatus !== 'running' || metadata.status !== 'running'
  const bottomTab = gameTabForSheet(sheet)

  return (
    <NarrationProvider
      gameId={gameId ?? ''}
      key={gameId ?? ''}
      messages={messages}
      ttsEnabled={live.snapshot?.messages.tts_enabled ?? false}
    >
      <GamePageShell
        status={gameStatus}
        thoughtsVisible={thoughtsVisible}
        onAdminClick={handleAdminClick}
        onToggleThoughts={toggleThoughts}
      >
        <GameStatusBanner
          activeName={activeName}
          connection={live.connection}
          metadata={metadata}
          outcomeSeatLife={outcomeSeatLife}
          outcomeSeatName={outcomeSeatName}
          priorityName={priorityName}
          publicState={publicState}
          terminal={terminal}
          turnStartedAt={turnStartedAt}
        />

        <main
          className={`game${seatRailCollapsed ? ' left-collapsed' : ''}${
            storyCollapsed ? ' right-collapsed' : ''
          }`}
        >
          <SeatRail
            activeSeat={publicState.active_seat}
            collapsed={seatRailCollapsed}
            hiddenBySeat={hiddenBySeat}
            pendingSeat={pendingSeat}
            players={players}
            turnStartedAt={terminal ? null : turnStartedAt}
            onOpenThoughts={openThoughts}
            onToggleCollapsed={() => setSeatRailCollapsed(value => !value)}
          />

          <section className="center">
            <SeatStrip
              activeSeat={publicState.active_seat}
              hiddenBySeat={hiddenBySeat}
              pendingSeat={pendingSeat}
              players={players}
              onOpenThoughts={openThoughts}
            />

            <GameTable
              bubbles={bubbles}
              events={history.events}
              hiddenBySeat={hiddenBySeat}
              messages={messages}
              metadataPendingSeat={metadata.pending_seat}
              objectNames={objectNames}
              pendingAction={pendingAction}
              publicState={publicState}
              talkEnabled={enabledLive}
              talkResetKey={gameId}
              onBubblePause={pause}
              onDismissThought={dismissThoughtBubble}
              onOpenCard={openCard}
              onOpenPending={() => setSheet({ kind: 'pending' })}
              onOpenStack={() => setSheet({ kind: 'stack' })}
              onOpenTalk={() => {
                markTalkSeen()
                setSheet({ kind: 'talk' })
              }}
              onOpenThoughts={openThoughts}
              onOpenZone={openZone}
            />
          </section>

          <StoryPanel
            collapsed={storyCollapsed}
            events={history.events}
            hasOlder={history.hasOlder}
            loadingOlder={history.loadingOlder}
            messages={messages}
            players={players}
            round={round}
            tab={storyTab}
            onLoadOlder={loadOlder}
            onTabChange={handleStoryTabChange}
            onToggleCollapsed={toggleStoryPanel}
          />
        </main>

        <BottomBar active={bottomTab} unreadCount={unreadCount} onSelect={selectTab} />

        <GameSheets
          connection={live.connection}
          diagnostics={diagnostics}
          events={history.events}
          fullState={fullState}
          gameId={gameId}
          hasOlder={history.hasOlder}
          isLive={metadataLive}
          lastError={live.error ?? history.error}
          loadingOlder={history.loadingOlder}
          messages={messages}
          metadata={metadata}
          objectNames={objectNames}
          objectsById={objectsById}
          pendingAction={pendingAction}
          players={players}
          publicState={publicState}
          round={round}
          sheet={sheet}
          thoughts={thoughts}
          username={adminUsername}
          onClose={closeSheet}
          onLoadOlder={loadOlder}
          onOpenCard={openCard}
          onResumed={handleResumed}
        />

        <AdminLoginModal
          opened={loginOpen}
          onClose={() => setLoginOpen(false)}
          onSuccess={() => setLoginOpen(false)}
        />
      </GamePageShell>
    </NarrationProvider>
  )
}
