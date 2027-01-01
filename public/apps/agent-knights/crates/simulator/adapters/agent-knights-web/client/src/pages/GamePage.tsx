import { Button, Container, Group, Paper, Progress, Stack, Text, Title, useMatches } from '@mantine/core'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useMemo, useState } from 'react'
import { Link, useParams, useSearchParams } from 'react-router'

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
import { PlaybackBar } from '../game/PlaybackBar'
import { GameTable } from '../game/GameTable'
import { SeatRail } from '../game/SeatRail'
import { SeatStrip } from '../game/SeatStrip'
import { StoryPanel, type StoryTab } from '../game/StoryPanel'
import { useAuthMe } from '../hooks/useAuth'
import { useGameHistory } from '../hooks/useGameHistory'
import { useGameLive } from '../hooks/useGameLive'
import { parsePlaybackTimestamp, useGamePlayback } from '../hooks/useGamePlayback'
import { thoughtsFromHistory, useThoughtBubbles } from '../hooks/useThoughts'

export const GamePage = () => {
  const { gameId } = useParams()
  const [searchParams] = useSearchParams()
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
  const wantPlayback = searchParams.has('playback')
  const [playbackMode, setPlaybackMode] = useState(wantPlayback)
  useEffect(() => {
    setPlaybackMode(wantPlayback)
  }, [gameId, wantPlayback])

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
  const liveResolved = useMemo(() => resolveGameState(live.snapshot?.state), [live.snapshot?.state])
  const livePublicState = liveResolved?.publicState ?? null
  const liveFullState = liveResolved?.fullState ?? null
  const livePendingAction = liveResolved?.pendingAction ?? null
  const liveMessages = live.snapshot?.messages.messages ?? []
  const liveRound = live.snapshot?.messages.round ?? null

  const notLive = Boolean(metadata) && !metadataLive && !live.snapshot
  const playbackActive = playbackMode || notLive
  const playbackEnabled =
    Boolean(gameId) &&
    watchReady &&
    metadataQuery.isSuccess &&
    (playbackMode || metadataQuery.data?.live === false)
  const playback = useGamePlayback(gameId, playbackEnabled)
  const playbackTrackReady = playbackActive && playback.ready
  const usingPlayback = playbackTrackReady && playback.frameState !== null
  const publicState = usingPlayback ? playback.frameState?.publicState ?? null : livePublicState
  const fullState = usingPlayback ? null : liveFullState
  const pendingAction = usingPlayback ? null : livePendingAction
  const messages = usingPlayback ? playback.visibleMessages : liveMessages
  const round = usingPlayback ? null : liveRound

  const events = useMemo(() => {
    if (!usingPlayback || playback.absoluteTimeMs === null) return history.events
    const cutoff = playback.absoluteTimeMs
    return history.events.filter(event => parsePlaybackTimestamp(event.occurred_at) <= cutoff)
  }, [usingPlayback, playback.absoluteTimeMs, history.events])

  const turnStartedAt = useMemo(() => {
    if (!publicState || usingPlayback) return null
    const first = history.events.find(
      event =>
        event.payload.type === 'game' &&
        event.payload.round === publicState.round &&
        event.payload.turn === publicState.turn,
    )
    if (!first) return null
    const time = Date.parse(first.occurred_at.replace(/(\.\d{3})\d+/, '$1'))
    return Number.isFinite(time) ? time : null
  }, [history.events, publicState, usingPlayback])

  const thoughts = useMemo(() => thoughtsFromHistory(events), [events])
  const {
    bubbles,
    pause,
    dismiss: dismissThoughtBubble,
  } = useThoughtBubbles(
    thoughts,
    thoughtsVisible && enabledLive && history.loaded && !usingPlayback,
    gameId,
  )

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
    setPlaybackMode(false)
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

  if (notLive && !playbackTrackReady) {
    const diagnostics: GameDiagnostics = {
      metadata,
      live: null,
      pending_action_id: null,
      last_error: playback.errorMessage ?? live.error ?? history.error ?? null,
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
                {playback.building
                  ? 'Building playback track'
                  : playback.errorMessage
                    ? 'Playback unavailable'
                    : metadata.status === 'running'
                      ? 'This game is not live'
                      : `Game ${statusLabel(metadata.status).toLowerCase()}`}
              </Title>
              {playback.building ? (
                <Stack gap="xs">
                  <Text c="dimmed" size="sm">
                    Rebuilding the game from its action log snapshot by snapshot.
                  </Text>
                  <Progress
                    aria-label="Playback build progress"
                    color="accent"
                    size="sm"
                    value={playback.status?.progress_percent ?? 0}
                  />
                  <Text c="dimmed" size="xs">
                    {playback.status?.progress_percent ?? 0}%
                  </Text>
                </Stack>
              ) : (
                <>
                  {playback.errorMessage && (
                    <Text c="dimmed" size="sm">
                      {playback.errorMessage}
                    </Text>
                  )}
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
                </>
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
            {playbackActive ? 'Loading playback frame…' : 'Loading live table…'}
          </Text>
        </Container>
      </GamePageShell>
    )
  }

  const players = publicState.players
  const activeName = activeSeatName(publicState)
  const priorityName = prioritySeatName(publicState)
  const pendingSeat = usingPlayback ? null : (pendingAction?.seat ?? metadata.pending_seat)
  const diagnostics: GameDiagnostics = {
    metadata,
    live: usingPlayback
      ? null
      : {
          connection: live.connection,
          viewer: live.snapshot?.state.view ?? null,
          messages: messages.length,
          history_events: events.length,
        },
    pending_action_id: pendingAction?.action_id ?? null,
    last_error: usingPlayback ? playback.errorMessage : live.error ?? history.error ?? null,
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
  const terminal = usingPlayback
    ? gameStatus !== 'running'
    : gameStatus !== 'running' || metadata.status !== 'running'
  const connection = usingPlayback ? 'live' : live.connection
  const bottomTab = gameTabForSheet(sheet)

  return (
    <NarrationProvider
      gameId={gameId ?? ''}
      key={gameId ?? ''}
      messages={messages}
      ttsEnabled={usingPlayback ? false : (live.snapshot?.messages.tts_enabled ?? false)}
    >
      <GamePageShell
        status={gameStatus}
        thoughtsVisible={thoughtsVisible}
        onAdminClick={handleAdminClick}
        onToggleThoughts={toggleThoughts}
      >
        <GameStatusBanner
          activeName={activeName}
          connection={connection}
          metadata={metadata}
          outcomeSeatLife={outcomeSeatLife}
          outcomeSeatName={outcomeSeatName}
          priorityName={priorityName}
          publicState={publicState}
          terminal={terminal}
          turnStartedAt={turnStartedAt}
        />

        <PlaybackBar
          active={playbackActive}
          canReturnLive={metadataLive || Boolean(live.snapshot)}
          playback={playback}
          onToggleMode={() => setPlaybackMode(value => !value)}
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
              events={events}
              hiddenBySeat={hiddenBySeat}
              messages={messages}
              metadataPendingSeat={usingPlayback ? null : metadata.pending_seat}
              objectNames={objectNames}
              pendingAction={pendingAction}
              publicState={publicState}
              talkEnabled={enabledLive && !usingPlayback}
              talkResetKey={usingPlayback ? `playback-${gameId}` : gameId}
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
            events={events}
            hasOlder={usingPlayback ? false : history.hasOlder}
            loadingOlder={usingPlayback ? false : history.loadingOlder}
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
          connection={connection}
          diagnostics={diagnostics}
          events={events}
          fullState={fullState}
          gameId={gameId}
          hasOlder={usingPlayback ? false : history.hasOlder}
          isLive={metadataLive && !usingPlayback}
          lastError={usingPlayback ? playback.errorMessage : live.error ?? history.error}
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
