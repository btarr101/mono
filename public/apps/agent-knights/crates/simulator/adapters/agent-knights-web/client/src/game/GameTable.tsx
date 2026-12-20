import type {
  AttackTargetView,
  FullGameState,
  GameObjectView,
  HistoryEvent,
  PublicGameState,
} from '../api/types'
import { ActionTimer } from '../components/ActionTimer'
import { CardArt } from '../components/CardArt'
import { ProseText } from '../components/ProseText'
import type { PileKind } from '../components/ZonePile'
import type { TalkBubble } from '../hooks/useTalkBubbles'
import type { ThoughtBubble } from '../hooks/useThoughts'
import { phaseLabel, prioritySeatName, thoughtStamp } from './game-format'
import { SeatMat } from './SeatMat'

interface GameTableProps {
  publicState: PublicGameState
  fullState: FullGameState | null
  events: HistoryEvent[]
  bubbles: Record<number, ThoughtBubble>
  talkBubbles: Record<number, TalkBubble>
  metadataPendingSeat: number | null
  onOpenThoughts: (seat?: number | null) => void
  onOpenCard: (card: GameObjectView, count?: number, attachments?: GameObjectView[]) => void
  onOpenZone: (
    seat: number,
    kind: PileKind | 'hand',
    cards: GameObjectView[],
    title: string,
  ) => void
  onOpenTalk: () => void
  onOpenStack: () => void
  onOpenPending: () => void
  onBubblePause: (seat: number, paused: boolean) => void
  onTalkBubblePause: (seat: number, paused: boolean) => void
}

export const GameTable = ({
  publicState,
  fullState,
  events,
  bubbles,
  talkBubbles,
  metadataPendingSeat,
  onOpenThoughts,
  onOpenCard,
  onOpenZone,
  onOpenTalk,
  onOpenStack,
  onOpenPending,
  onBubblePause,
  onTalkBubblePause,
}: GameTableProps) => {
  const players = publicState.players
  const seatCount = players.length
  const attachmentsByHost = new Map<number, GameObjectView[]>()
  for (const card of publicState.battlefield) {
    if (card.attached_to?.kind === 'object') {
      const attached = attachmentsByHost.get(card.attached_to.object_id)
      if (attached) attached.push(card)
      else attachmentsByHost.set(card.attached_to.object_id, [card])
    }
  }
  const hiddenBySeat = new Map((fullState?.hidden ?? []).map(hidden => [hidden.seat, hidden]))
  const pendingAction = fullState?.pending_game_action ?? null
  const pendingSeat = pendingAction?.seat ?? metadataPendingSeat
  const stackTop = publicState.stack[publicState.stack.length - 1] ?? null
  const combat = publicState.combat
  const attackers = combat?.attackers ?? []
  const blockers = combat?.blockers ?? []
  const priorityName = prioritySeatName(publicState)

  const pendingSeatName =
    pendingSeat === null
      ? null
      : (players.find(player => player.seat === pendingSeat)?.player_name ?? `seat ${pendingSeat}`)

  const cardName = (objectId: number) =>
    publicState.battlefield.find(card => card.object_id === objectId)?.name ?? `object ${objectId}`
  const attackTargetLabel = (target: AttackTargetView) =>
    target.kind === 'player'
      ? (players.find(player => player.seat === target.seat)?.player_name ?? target.name)
      : cardName(target.object_id)
  const blockerSuffix =
    blockers.length === 0
      ? 'no blockers'
      : `${blockers.length} blocker${blockers.length === 1 ? '' : 's'}`
  const combatSummary =
    attackers.length === 0 ? null : attackers.length === 1 ? (
      <span className="chip">
        <span className="cn">{cardName(attackers[0]!.creature)}</span> attacks{' '}
        <ProseText players={players} text={attackTargetLabel(attackers[0]!.target)} /> ·{' '}
        {blockerSuffix}
      </span>
    ) : (
      <span className="chip">
        {attackers.length} attackers · {blockerSuffix}
      </span>
    )

  return (
    <div className={`table seats-${Math.min(Math.max(seatCount, 2), 4)}`}>
      <div className="shared">
        {pendingSeatName ? (
          <button className="pending" type="button" onClick={onOpenPending}>
            <span className="pulse" />
            <span>
              <span className={`pn pn-${(pendingSeat ?? 0) % 4}`}>{pendingSeatName}</span> is
              deciding
            </span>
            {pendingAction?.expires_at && <ActionTimer expiresAt={pendingAction.expires_at} />}
            <span className="chev">›</span>
          </button>
        ) : (
          <div className="pending pending-quiet">
            <span className="chev">No pending decision</span>
          </div>
        )}

        <div className="shared-center">
          {stackTop ? (
            <button
              aria-label={`Stack — ${publicState.stack.length} items`}
              className="stack-btn"
              title={`Stack — ${publicState.stack.length} items`}
              type="button"
              onClick={onOpenStack}
            >
              {publicState.stack.slice(-3).map((item, index, visible) => (
                <span
                  className={`stack-card ${
                    index === visible.length - 1 ? 'front' : index === 0 ? 'back2' : 'back1'
                  }`}
                  key={item.object_id}
                >
                  <CardArt name={item.name} />
                </span>
              ))}
              <span className="stack-count">{publicState.stack.length}</span>
            </button>
          ) : (
            <div className="phase-dial">
              <b>{phaseLabel(publicState.phase, publicState.step)}</b>
              <span className="priority-ring">
                <i />
                {priorityName ? (
                  <ProseText players={players} text={`Priority: ${priorityName}`} />
                ) : (
                  'No priority'
                )}
              </span>
            </div>
          )}
        </div>

        {combatSummary ? (
          <div className="zone combat">
            <span className="label">Combat</span>
            {combatSummary}
          </div>
        ) : (
          <div className="zone combat">
            <span className="label">Combat</span>
            <span className="chip">No attacks</span>
          </div>
        )}
      </div>

      {players.map(player => {
        const seat = player.seat
        const cards = publicState.battlefield.filter(
          card => card.controller === seat && card.attached_to?.kind !== 'object',
        )
        const bubble = bubbles[seat]
        const bubbleStamp = bubble ? thoughtStamp(bubble.thought, events) : ''
        return (
          <SeatMat
            attachmentsByHost={attachmentsByHost}
            bubble={bubble}
            bubbleStamp={bubbleStamp}
            cards={cards}
            hidden={hiddenBySeat.get(seat)}
            isActiveTurn={publicState.active_seat === seat}
            key={seat}
            pendingSeat={pendingSeat}
            player={player}
            players={players}
            seat={seat}
            talkBubble={talkBubbles[seat]}
            onBubblePause={onBubblePause}
            onOpenCard={onOpenCard}
            onOpenTalk={onOpenTalk}
            onOpenThoughts={onOpenThoughts}
            onOpenZone={onOpenZone}
            onTalkBubblePause={onTalkBubblePause}
          />
        )
      })}
    </div>
  )
}
