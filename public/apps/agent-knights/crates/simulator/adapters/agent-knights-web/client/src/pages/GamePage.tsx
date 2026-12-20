import { useMediaQuery } from '@mantine/hooks'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback, useMemo, useState } from 'react'
import { Link, useParams } from 'react-router'

import { fetchGameMetadata, watchGame } from '../api/games'
import type {
  FullPlayerHiddenState,
  GameObjectView,
  GameStateView,
  GameStatus,
  HistoryEvent,
  ThoughtRecord,
} from '../api/types'
import { AdminLoginModal } from '../components/AdminLoginModal'
import { AdminSheet } from '../components/AdminSheet'
import { CardDetailModal } from '../components/CardDetailModal'
import { GameSheet } from '../components/GameSheet'
import { HistoryList } from '../components/HistoryList'
import { MessageList } from '../components/MessageList'
import { PendingModal } from '../components/PendingModal'
import { ProseText } from '../components/ProseText'
import { ResumePanel } from '../components/ResumePanel'
import { RoundCard } from '../components/RoundCard'
import { StackModal } from '../components/StackModal'
import { ThoughtsModal } from '../components/ThoughtsModal'
import { ZoneModal } from '../components/ZoneModal'
import type { PileKind } from '../components/ZonePile'
import { BottomBar } from '../game/BottomBar'
import { activeSeatName, prioritySeatName, statusLabel, turnLabel } from '../game/game-format'
import { GameHeader } from '../game/GameHeader'
import { GameTable } from '../game/GameTable'
import { SeatRail } from '../game/SeatRail'
import { SeatStrip } from '../game/SeatStrip'
import { StoryPanel } from '../game/StoryPanel'
import { TurnTimer } from '../game/TurnTimer'
import { useAuthMe } from '../hooks/useAuth'
import { useGameHistory } from '../hooks/useGameHistory'
import { useGameLive } from '../hooks/useGameLive'
import { useTalkBubbles } from '../hooks/useTalkBubbles'
import { thoughtsFromHistory, useThoughtBubbles } from '../hooks/useThoughts'

type SheetState =
  | null
  | { kind: 'thoughts'; seat: number | null }
  | { kind: 'stack' }
  | { kind: 'talk' }
  | { kind: 'history' }
  | { kind: 'admin' }
  | { kind: 'pending' }
  | { kind: 'card'; card: GameObjectView; count?: number; attachments?: GameObjectView[] }
  | { kind: 'zone'; title: string; subtitle?: string; cards: GameObjectView[]; emptyText: string }

const resolveGameState = (view: GameStateView | undefined) => {
  if (!view) return null
  switch (view.view) {
    case 'full':
      return { publicState: view.state.public, fullState: view.state }
    case 'seat':
      return { publicState: view.state.public, fullState: null }
    case 'public':
      return { publicState: view.state, fullState: null }
  }
}

export const GamePage = () => {
  const { gameId } = useParams()
  const queryClient = useQueryClient()
  const authQuery = useAuthMe()
  const isAdmin = authQuery.data?.admin ?? false
  const adminUsername = authQuery.data?.username ?? null
  const isWide = Boolean(useMediaQuery('(min-width: 1200px)'))

  const [loginOpen, setLoginOpen] = useState(false)
  const [thoughtsVisible, setThoughtsVisible] = useState(true)
  const [sheet, setSheet] = useState<SheetState>(null)
  const [talkSeenThrough, setTalkSeenThrough] = useState(0)
  const [storyTalkVisible, setStoryTalkVisible] = useState(false)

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
  const resolved = resolveGameState(live.snapshot?.state)
  const publicState = resolved?.publicState ?? null
  const fullState = resolved?.fullState ?? null
  const messages = live.snapshot?.messages.messages ?? []
  const round = live.snapshot?.messages.round ?? null
  const pendingAction = fullState?.pending_game_action ?? null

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
  const { bubbles, pause } = useThoughtBubbles(thoughts, thoughtsVisible && enabledLive)
  const { bubbles: talkBubbles, pause: pauseTalkBubble } = useTalkBubbles(messages, enabledLive)

  const hiddenBySeat = useMemo(
    () => new Map((fullState?.hidden ?? []).map(hidden => [hidden.seat, hidden])),
    [fullState],
  ) as Map<number, FullPlayerHiddenState>

  const objectNames = useMemo(() => {
    const names = new Map<number, string>()
    const addCard = (card: GameObjectView) => names.set(card.object_id, card.name)
    publicState?.battlefield.forEach(addCard)
    publicState?.stack.forEach(item => names.set(item.object_id, item.name))
    publicState?.players.forEach(player => {
      player.graveyard.forEach(addCard)
      player.exile.forEach(addCard)
      player.command_zone.forEach(addCard)
    })
    fullState?.hidden.forEach(hidden => {
      hidden.hand.forEach(addCard)
      hidden.library.forEach(addCard)
    })
    return names
  }, [publicState, fullState])

  const maxMessageId = messages.reduce((max, message) => Math.max(max, message.message_id), 0)
  const talkSheetOpen = sheet?.kind === 'talk'
  const talkCurrentlyVisible = talkSheetOpen || (storyTalkVisible && isWide)
  const effectiveSeenThrough = talkCurrentlyVisible
    ? Math.max(talkSeenThrough, maxMessageId)
    : talkSeenThrough
  const unreadCount = messages.filter(message => message.message_id > effectiveSeenThrough).length

  const closeSheet = useCallback(() => {
    setTalkSeenThrough(previous => Math.max(previous, maxMessageId))
    setSheet(null)
  }, [maxMessageId])
  const openThoughts = useCallback((seat?: number | null) => {
    setSheet({ kind: 'thoughts', seat: seat ?? null })
  }, [])
  const openCard = useCallback(
    (card: GameObjectView, count?: number, attachments?: GameObjectView[]) => {
      setSheet({ kind: 'card', card, count, attachments })
    },
    [],
  )
  const openZone = useCallback(
    (_seat: number, kind: PileKind | 'hand', cards: GameObjectView[], title: string) => {
      const subtitle =
        kind === 'library'
          ? 'Face-down pile — omniscient view lists the library top to bottom.'
          : kind === 'hand'
            ? 'Omniscient spectator view.'
            : undefined
      setSheet({
        kind: 'zone',
        title,
        subtitle,
        cards,
        emptyText: 'No cards in this zone yet.',
      })
    },
    [],
  )
  const handleStoryTalkVisible = useCallback(
    (visible: boolean) => {
      setStoryTalkVisible(visible)
      if (visible && isWide) {
        setTalkSeenThrough(previous => Math.max(previous, maxMessageId))
      }
    },
    [isWide, maxMessageId],
  )
  const handleAdminClick = () => {
    if (isAdmin) {
      setSheet({ kind: 'admin' })
    } else {
      setLoginOpen(true)
    }
  }
  const handleResumed = () => {
    void queryClient.invalidateQueries({ queryKey: ['game', gameId, 'metadata'] })
    live.reconnect()
  }

  const bottomTab: 'table' | 'talk' | 'history' =
    sheet?.kind === 'talk' ? 'talk' : sheet?.kind === 'history' ? 'history' : 'table'

  if (!gameId) {
    return (
      <div className="game-page">
        <div className="page-wrap">
          <Link className="btn" to="/">
            ← Back to live tables
          </Link>
          <div className="auth-card">
            <h2>Game unavailable</h2>
            <p>No game id was provided.</p>
          </div>
        </div>
      </div>
    )
  }

  if (watchQuery.isPending || (metadataQuery.isLoading && !metadata && !live.snapshot)) {
    return (
      <div className="game-page">
        <GameHeader
          status="running"
          thoughtsVisible={thoughtsVisible}
          onAdminClick={handleAdminClick}
          onToggleThoughts={() => setThoughtsVisible(value => !value)}
        />
        <div className="page-wrap muted-empty">Loading game…</div>
      </div>
    )
  }

  if (watchQuery.isError || metadataQuery.isError) {
    const message =
      (watchQuery.error instanceof Error ? watchQuery.error.message : null) ??
      (metadataQuery.error instanceof Error ? metadataQuery.error.message : null) ??
      'The game could not be loaded.'
    return (
      <div className="game-page">
        <div className="page-wrap">
          <Link className="btn" to="/">
            ← Back to live tables
          </Link>
          <div className="auth-card">
            <h2>Game not found</h2>
            <p>{message}</p>
          </div>
        </div>
      </div>
    )
  }

  if (!metadata) {
    return (
      <div className="game-page">
        <div className="page-wrap">
          <Link className="btn" to="/">
            ← Back to live tables
          </Link>
          <div className="auth-card">
            <h2>Game not found</h2>
            <p>The requested game does not exist.</p>
          </div>
        </div>
      </div>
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
    return (
      <div className="game-page">
        <GameHeader
          status={metadata.status}
          thoughtsVisible={thoughtsVisible}
          onAdminClick={handleAdminClick}
          onToggleThoughts={() => setThoughtsVisible(value => !value)}
        />
        <div className="page-wrap">
          <div className="auth-card" style={{ maxWidth: 520, marginTop: 24 }}>
            <h2>
              {metadata.status === 'running'
                ? 'This game is not live'
                : `Game ${statusLabel(metadata.status).toLowerCase()}`}
            </h2>
            {metadata.status === 'running' ? (
              <p>The persisted action log can be replayed by an admin to reopen the table.</p>
            ) : notLiveOutcome?.kind === 'winner' ? (
              <p>
                <b>Winner:</b> {notLiveWinnerName}
                {notLiveOutcome.reason ? ` — ${notLiveOutcome.reason}` : ''}
                {notLiveWinnerLife !== undefined ? ` · final life ${notLiveWinnerLife}` : ''}
              </p>
            ) : notLiveOutcome?.kind === 'draw' ? (
              <p>
                <b>Draw</b> — {notLiveOutcome.reason}
              </p>
            ) : (
              <p>{metadata.error ?? 'This game has ended.'}</p>
            )}
            {isAdmin ? (
              <ResumePanel gameId={gameId} onOpenLive={handleResumed} onReady={handleResumed} />
            ) : (
              <p>An admin can resume this persisted game.</p>
            )}
            <div style={{ marginTop: 14 }}>
              <Link className="btn" to="/">
                ← Live tables
              </Link>
            </div>
          </div>
        </div>
        {sheet?.kind === 'admin' && (
          <AdminSheet
            connection={live.connection}
            diagnostics={{ metadata, live: false }}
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
      </div>
    )
  }

  if (!publicState) {
    return (
      <div className="game-page">
        <GameHeader
          status={metadata.status}
          thoughtsVisible={thoughtsVisible}
          onAdminClick={handleAdminClick}
          onToggleThoughts={() => setThoughtsVisible(value => !value)}
        />
        <div className="page-wrap muted-empty">Loading live table…</div>
      </div>
    )
  }

  const players = publicState.players
  const activeName = activeSeatName(publicState)
  const priorityName = prioritySeatName(publicState)
  const pendingSeat = pendingAction?.seat ?? metadata.pending_seat
  const diagnostics = {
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

  const sheetFor = (historyEvents: HistoryEvent[], thoughtList: ThoughtRecord[]) => {
    if (!sheet) return null
    switch (sheet.kind) {
      case 'thoughts':
        return (
          <ThoughtsModal
            events={historyEvents}
            hasOlder={history.hasOlder}
            initialSeat={sheet.seat}
            key={sheet.seat ?? 'all'}
            loadingOlder={history.loadingOlder}
            players={players}
            thoughts={thoughtList}
            onClose={closeSheet}
            onLoadOlder={() => void history.loadOlder()}
          />
        )
      case 'stack':
        return <StackModal players={players} stack={publicState.stack} onClose={closeSheet} />
      case 'talk':
        return (
          <GameSheet opened title="Table talk" onClose={closeSheet}>
            <div className="story-scroll">
              <MessageList messages={messages} players={players} />
            </div>
            <RoundCard key={round?.round_id ?? 'idle'} players={players} round={round} />
          </GameSheet>
        )
      case 'history':
        return (
          <GameSheet opened title="History" onClose={closeSheet}>
            <HistoryList
              allowThoughtToggle
              events={historyEvents}
              hasOlder={history.hasOlder}
              loadingOlder={history.loadingOlder}
              players={players}
              showThoughts={false}
              onLoadOlder={() => void history.loadOlder()}
            />
          </GameSheet>
        )
      case 'admin':
        return (
          <AdminSheet
            connection={live.connection}
            diagnostics={diagnostics}
            gameId={gameId}
            isLive={metadataLive}
            lastError={live.error ?? history.error}
            metadata={metadata}
            round={round}
            username={adminUsername}
            onClose={closeSheet}
            onResumed={handleResumed}
          />
        )
      case 'pending':
        if (!pendingAction) return null
        return (
          <PendingModal
            action={pendingAction}
            objectNames={objectNames}
            players={players}
            onClose={closeSheet}
          />
        )
      case 'card':
        return (
          <CardDetailModal
            attachmentCards={sheet.attachments ?? []}
            buffs={sheet.card.buffs}
            card={sheet.card}
            count={sheet.count}
            key={sheet.card.object_id}
            players={players}
            onClose={closeSheet}
          />
        )
      case 'zone':
        return (
          <ZoneModal
            cards={sheet.cards}
            emptyText={sheet.emptyText}
            subtitle={sheet.subtitle}
            title={sheet.title}
            onClose={closeSheet}
            onSelectCard={openCard}
          />
        )
      default: {
        const exhaustive: never = sheet
        return exhaustive
      }
    }
  }

  const gameStatus: GameStatus = publicState.status
  const terminal = gameStatus !== 'running' || metadata.status !== 'running'

  return (
    <div className="game-page">
      <GameHeader
        status={gameStatus}
        thoughtsVisible={thoughtsVisible}
        onAdminClick={handleAdminClick}
        onToggleThoughts={() => setThoughtsVisible(value => !value)}
      />

      <div className="statusbar">
        <strong>{turnLabel(publicState)}</strong>
        {terminal && (
          <>
            <span className="sep">·</span>
            <span>Final</span>
          </>
        )}
        {!terminal && activeName && (
          <>
            <span className="sep">·</span>
            <span>
              <ProseText players={players} text={`${activeName}'s turn`} />
            </span>
            {turnStartedAt !== null && (
              <>
                <span className="sep">·</span>
                <TurnTimer className="turn-timer" prefix="Turn time " startedAt={turnStartedAt} />
              </>
            )}
          </>
        )}
        {!terminal && priorityName && (
          <>
            <span className="sep">·</span>
            <span>
              Priority: <ProseText players={players} text={priorityName} />
            </span>
          </>
        )}
      </div>

      {live.connection === 'reconnecting' && (
        <div className="reconnect-banner" role="status">
          Reconnecting… showing the last snapshot while the live feed recovers.
        </div>
      )}

      {terminal && (
        <div className="outcome-banner" role="status">
          {outcome?.kind === 'winner' ? (
            <>
              <b>Winner:</b> <ProseText players={players} text={outcomeSeatName ?? ''} /> —{' '}
              {outcome.reason}
              {outcomeSeatLife !== undefined ? ` · final life ${outcomeSeatLife}` : ''}
            </>
          ) : outcome?.kind === 'draw' ? (
            <>
              <b>Draw</b> — {outcome.reason}
            </>
          ) : (
            <>
              <b>{statusLabel(metadata.status)}</b>
              {metadata.error ? ` — ${metadata.error}` : ''}
            </>
          )}
        </div>
      )}

      <main className="game">
        <SeatRail
          activeSeat={publicState.active_seat}
          hiddenBySeat={hiddenBySeat}
          pendingSeat={pendingSeat}
          players={players}
          turnStartedAt={terminal ? null : turnStartedAt}
          onOpenThoughts={openThoughts}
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
            fullState={fullState}
            metadataPendingSeat={metadata.pending_seat}
            publicState={publicState}
            talkBubbles={talkBubbles}
            onBubblePause={pause}
            onOpenCard={openCard}
            onOpenPending={() => {
              if (pendingAction) setSheet({ kind: 'pending' })
            }}
            onOpenStack={() => setSheet({ kind: 'stack' })}
            onOpenTalk={() => {
              setTalkSeenThrough(previous => Math.max(previous, maxMessageId))
              setSheet({ kind: 'talk' })
            }}
            onOpenThoughts={openThoughts}
            onOpenZone={openZone}
            onTalkBubblePause={pauseTalkBubble}
          />
        </section>

        <StoryPanel
          events={history.events}
          hasOlder={history.hasOlder}
          loadingOlder={history.loadingOlder}
          messages={messages}
          players={players}
          round={round}
          onLoadOlder={() => void history.loadOlder()}
          onTalkVisibleChange={handleStoryTalkVisible}
        />
      </main>

      <BottomBar
        active={bottomTab}
        unreadCount={unreadCount}
        onSelect={tab => {
          setTalkSeenThrough(previous => Math.max(previous, maxMessageId))
          if (tab === 'table') setSheet(null)
          if (tab === 'talk') setSheet({ kind: 'talk' })
          if (tab === 'history') setSheet({ kind: 'history' })
        }}
      />

      {sheetFor(history.events, thoughts)}

      <AdminLoginModal
        opened={loginOpen}
        onClose={() => setLoginOpen(false)}
        onSuccess={() => setLoginOpen(false)}
      />
    </div>
  )
}
