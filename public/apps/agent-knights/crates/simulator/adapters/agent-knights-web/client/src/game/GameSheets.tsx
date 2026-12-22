import type {
  FullGameState,
  GameMessage,
  GameMetadata,
  GameObjectView,
  HistoryEvent,
  MessageRoundView,
  PendingGameAction,
  PublicGameState,
  PublicPlayerState,
  ThoughtRecord,
} from '../api/types'
import { AdminSheet } from '../components/AdminSheet'
import { CardDetailModal } from '../components/CardDetailModal'
import { EmptyZone } from '../components/EmptyZone'
import { GameSheet } from '../components/GameSheet'
import { HistoryList } from '../components/HistoryList'
import { MessageList } from '../components/MessageList'
import { PendingModal } from '../components/PendingModal'
import { RoundCard } from '../components/RoundCard'
import { StackModal } from '../components/StackModal'
import { ThoughtsModal } from '../components/ThoughtsModal'
import { ZoneModal } from '../components/ZoneModal'
import type { LiveConnection } from '../hooks/useGameLive'
import { attachmentsForObject, type GameSheetState, resolveZoneSheet } from './game-state'
import type { GameDiagnostics } from './GameDiagnostics'

interface GameSheetsProps {
  sheet: GameSheetState
  gameId: string
  metadata: GameMetadata
  isLive: boolean
  connection: LiveConnection
  lastError: string | null
  username: string | null
  diagnostics: GameDiagnostics
  players: PublicPlayerState[]
  publicState: PublicGameState
  fullState: FullGameState | null
  pendingAction: PendingGameAction | null
  objectsById: ReadonlyMap<number, GameObjectView>
  objectNames: ReadonlyMap<number, string>
  thoughts: ThoughtRecord[]
  messages: GameMessage[]
  round: MessageRoundView | null
  events: HistoryEvent[]
  hasOlder: boolean
  loadingOlder: boolean
  onLoadOlder: () => void
  onClose: () => void
  onOpenCard: (card: GameObjectView, count?: number) => void
  onResumed: () => void
}

export const GameSheets = ({
  sheet,
  gameId,
  metadata,
  isLive,
  connection,
  lastError,
  username,
  diagnostics,
  players,
  publicState,
  fullState,
  pendingAction,
  objectsById,
  objectNames,
  thoughts,
  messages,
  round,
  events,
  hasOlder,
  loadingOlder,
  onLoadOlder,
  onClose,
  onOpenCard,
  onResumed,
}: GameSheetsProps) => {
  if (!sheet) return null

  switch (sheet.kind) {
    case 'thoughts':
      return (
        <ThoughtsModal
          events={events}
          hasOlder={hasOlder}
          initialSeat={sheet.seat}
          key={sheet.seat ?? 'all'}
          loadingOlder={loadingOlder}
          players={players}
          thoughts={thoughts}
          onClose={onClose}
          onLoadOlder={onLoadOlder}
        />
      )
    case 'stack':
      return (
        <StackModal
          objectNames={objectNames}
          players={players}
          stack={publicState.stack}
          onClose={onClose}
        />
      )
    case 'talk':
      return (
        <GameSheet opened title="Table talk" onClose={onClose}>
          <div className="story-scroll">
            <MessageList messages={messages} players={players} />
          </div>
          <RoundCard
            key={`${round?.round_id ?? 'idle'}-${round?.expires_at ?? ''}`}
            players={players}
            round={round}
          />
        </GameSheet>
      )
    case 'history':
      return (
        <GameSheet opened title="History" onClose={onClose}>
          <HistoryList
            allowThoughtToggle
            events={events}
            hasOlder={hasOlder}
            loadingOlder={loadingOlder}
            players={players}
            showThoughts={false}
            onLoadOlder={onLoadOlder}
          />
        </GameSheet>
      )
    case 'admin':
      return (
        <AdminSheet
          connection={connection}
          diagnostics={diagnostics}
          gameId={gameId}
          isLive={isLive}
          lastError={lastError}
          metadata={metadata}
          round={round}
          username={username}
          onClose={onClose}
          onResumed={onResumed}
        />
      )
    case 'pending':
      return pendingAction ? (
        <PendingModal
          action={pendingAction}
          objectNames={objectNames}
          players={players}
          onClose={onClose}
        />
      ) : (
        <GameSheet opened title="Pending decision" onClose={onClose}>
          <EmptyZone text="This decision has been resolved." />
        </GameSheet>
      )
    case 'card': {
      const card = objectsById.get(sheet.objectId)
      if (!card) {
        return (
          <GameSheet opened title="Card" onClose={onClose}>
            <EmptyZone text="This card is no longer on the table." />
          </GameSheet>
        )
      }
      return (
        <CardDetailModal
          attachmentCards={attachmentsForObject(publicState, card.object_id)}
          buffs={card.buffs}
          card={card}
          count={sheet.count}
          key={card.object_id}
          players={players}
          onClose={onClose}
        />
      )
    }
    case 'zone': {
      const info = resolveZoneSheet(players, fullState, sheet.seat, sheet.zone)
      return (
        <ZoneModal
          cards={info.cards}
          emptyText={info.emptyText}
          subtitle={info.subtitle}
          title={info.title}
          onClose={onClose}
          onSelectCard={onOpenCard}
        />
      )
    }
    default: {
      const exhaustive: never = sheet
      return exhaustive
    }
  }
}
