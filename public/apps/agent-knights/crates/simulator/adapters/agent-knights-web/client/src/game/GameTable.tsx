import { useMemo } from 'react'

import type {
  FullPlayerHiddenState,
  GameMessage,
  GameObjectView,
  HistoryEvent,
  PendingGameAction,
  PublicGameState,
} from '../api/types'
import { ActionTimer } from '../components/ActionTimer'
import { CardArt } from '../components/CardArt'
import { ProseText } from '../components/ProseText'
import type { PileKind } from '../components/ZonePile'
import { useTalkBubbles } from '../hooks/useTalkBubbles'
import type { ThoughtBubble } from '../hooks/useThoughts'
import {
  buildThoughtStampIndex,
  objectDisplayName,
  phaseLabel,
  playerDisplayName,
  prioritySeatName,
  targetDisplayName,
  thoughtStamp,
} from './game-format'
import { SeatMat } from './SeatMat'

interface GameTableProps {
  publicState: PublicGameState
  hiddenBySeat: Map<number, FullPlayerHiddenState>
  pendingAction: PendingGameAction | null
  objectNames: ReadonlyMap<number, string>
  events: HistoryEvent[]
  bubbles: Record<number, ThoughtBubble>
  messages: GameMessage[]
  talkEnabled: boolean
  talkResetKey?: string | number
  metadataPendingSeat: number | null
  onOpenThoughts: (seat?: number | null) => void
  onOpenCard: (card: GameObjectView, count?: number) => void
  onOpenZone: (seat: number, kind: PileKind | 'hand') => void
  onOpenTalk: () => void
  onOpenStack: () => void
  onOpenPending: () => void
  onBubblePause: (seat: number, paused: boolean) => void
  onDismissThought: (seat: number) => void
}

const EMPTY_CARDS: GameObjectView[] = []

export const GameTable = ({
  publicState,
  hiddenBySeat,
  pendingAction,
  objectNames,
  events,
  bubbles,
  messages,
  talkEnabled,
  talkResetKey,
  metadataPendingSeat,
  onOpenThoughts,
  onOpenCard,
  onOpenZone,
  onOpenTalk,
  onOpenStack,
  onOpenPending,
  onBubblePause,
  onDismissThought,
}: GameTableProps) => {
  const {
    bubbles: talkBubbles,
    pause: pauseTalkBubble,
    dismiss: dismissTalkBubble,
  } = useTalkBubbles(messages, talkEnabled, talkResetKey)
  const players = publicState.players
  const seatCount = players.length

  const attachmentsByHost = useMemo(() => {
    const map = new Map<number, GameObjectView[]>()
    for (const card of publicState.battlefield) {
      if (card.attached_to?.kind === 'object') {
        const attached = map.get(card.attached_to.object_id)
        if (attached) attached.push(card)
        else map.set(card.attached_to.object_id, [card])
      }
    }
    return map
  }, [publicState.battlefield])

  const cardsBySeat = useMemo(() => {
    const map = new Map<number, GameObjectView[]>()
    for (const card of publicState.battlefield) {
      if (card.attached_to?.kind === 'object') continue
      const cards = map.get(card.controller)
      if (cards) cards.push(card)
      else map.set(card.controller, [card])
    }
    return map
  }, [publicState.battlefield])

  const stampIndex = useMemo(() => buildThoughtStampIndex(events), [events])

  const pendingSeat = pendingAction?.seat ?? metadataPendingSeat
  const stackTop = publicState.stack[publicState.stack.length - 1] ?? null
  const combat = publicState.combat
  const attackers = combat?.attackers ?? []
  const blockers = combat?.blockers ?? []
  const priorityName = prioritySeatName(publicState)

  const pendingSeatName = pendingSeat === null ? null : playerDisplayName(players, pendingSeat)

  const singleAttacker = attackers.length === 1 ? attackers[0] : null
  const blockerSuffix =
    blockers.length === 0
      ? 'no blockers'
      : `${blockers.length} blocker${blockers.length === 1 ? '' : 's'}`
  const combatSummary =
    attackers.length === 0 ? null : singleAttacker ? (
      <span className="chip">
        <span className="cn">{objectDisplayName(objectNames, singleAttacker.creature)}</span>{' '}
        attacks{' '}
        <ProseText
          players={players}
          text={targetDisplayName(singleAttacker.target, players, objectNames)}
        />{' '}
        · {blockerSuffix}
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
          pendingAction ? (
            <button className="pending" type="button" onClick={onOpenPending}>
              <span className="pulse" />
              <span>
                <span className={`pn pn-${(pendingSeat ?? 0) % 4}`}>{pendingSeatName}</span> is
                deciding
              </span>
              {pendingAction.expires_at && <ActionTimer expiresAt={pendingAction.expires_at} />}
              <span className="chev">›</span>
            </button>
          ) : (
            <div className="pending pending-readonly">
              <span className="pulse" />
              <span>
                <span className={`pn pn-${(pendingSeat ?? 0) % 4}`}>{pendingSeatName}</span> is
                deciding
              </span>
            </div>
          )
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
        const cards = cardsBySeat.get(seat) ?? EMPTY_CARDS
        const bubble = bubbles[seat]
        const bubbleStamp = bubble ? thoughtStamp(bubble.thought, stampIndex) : ''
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
            onDismissTalk={dismissTalkBubble}
            onDismissThought={onDismissThought}
            onOpenCard={onOpenCard}
            onOpenTalk={onOpenTalk}
            onOpenThoughts={onOpenThoughts}
            onOpenZone={onOpenZone}
            onTalkBubblePause={pauseTalkBubble}
          />
        )
      })}
    </div>
  )
}
