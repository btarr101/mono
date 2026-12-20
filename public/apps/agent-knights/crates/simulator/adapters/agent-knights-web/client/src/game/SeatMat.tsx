import type { CSSProperties } from 'react'
import { useMemo } from 'react'

import type {
  FullPlayerHiddenState,
  GameMessage,
  GameObjectView,
  PublicPlayerState,
} from '../api/types'
import { seatAvatar, seatColorVar } from '../brand'
import { CardArt } from '../components/CardArt'
import { CardTile } from '../components/CardTile'
import { ProseText } from '../components/ProseText'
import { type PileKind, ZonePile } from '../components/ZonePile'
import type { ThoughtBubble } from '../hooks/useThoughts'
import { CardStackTile } from './CardStackTile'
import { formatClock, groupBoard, phaseLabel, roundTurnLabel } from './game-format'

interface SeatMatProps {
  seat: number
  player: PublicPlayerState
  cards: GameObjectView[]
  hidden: FullPlayerHiddenState | undefined
  attachmentsByHost: Map<number, GameObjectView[]>
  pendingSeat: number | null
  bubble: ThoughtBubble | undefined
  bubbleStamp: string
  latestMessage: GameMessage | null
  players: PublicPlayerState[]
  onOpenThoughts: (seat: number) => void
  onOpenCard: (card: GameObjectView, count?: number, attachments?: GameObjectView[]) => void
  onOpenZone: (
    seat: number,
    kind: PileKind | 'hand',
    cards: GameObjectView[],
    title: string,
  ) => void
  onOpenTalk: () => void
  onBubblePause: (seat: number, paused: boolean) => void
}

export const SeatMat = ({
  seat,
  player,
  cards,
  hidden,
  attachmentsByHost,
  pendingSeat,
  bubble,
  bubbleStamp,
  latestMessage,
  players,
  onOpenThoughts,
  onOpenCard,
  onOpenZone,
  onOpenTalk,
  onBubblePause,
}: SeatMatProps) => {
  const grouped = useMemo(() => groupBoard(cards), [cards])
  const hand = hidden?.hand ?? []
  const library = hidden?.library ?? []
  const libraryCount = hidden ? library.length : player.library_size
  const thinking = pendingSeat === seat
  const visibleBubble = bubble?.visible ? bubble : null
  const showSpeech = !visibleBubble && latestMessage !== null
  const hasBoard = grouped.nonLands.length > 0 || grouped.lands.length > 0

  return (
    <section
      aria-label={`${player.player_name}'s board`}
      className={`mat mat-${seat}`}
      style={{ '--accent': seatColorVar(seat) } as CSSProperties}
    >
      <div className="mat-rail">
        <ZonePile
          count={libraryCount}
          kind="library"
          onOpen={() =>
            onOpenZone(seat, 'library', library, `${player.player_name} · Library (top to bottom)`)
          }
        />
        <ZonePile
          cards={player.graveyard}
          count={player.graveyard.length}
          kind="graveyard"
          onOpen={() =>
            onOpenZone(seat, 'graveyard', player.graveyard, `${player.player_name} · Graveyard`)
          }
        />
        <ZonePile
          cards={player.exile}
          count={player.exile.length}
          kind="exile"
          onOpen={() => onOpenZone(seat, 'exile', player.exile, `${player.player_name} · Exile`)}
        />
      </div>

      <div className="mat-main">
        <div className="mat-head">
          <button
            aria-label={`${player.player_name}'s thoughts`}
            className="avatar-btn"
            title={`View ${player.player_name}'s thoughts`}
            type="button"
            onClick={() => onOpenThoughts(seat)}
          >
            <img alt="" src={seatAvatar(seat)} />
          </button>
          <span className="nm">{player.player_name}</span>
          {thinking && (
            <span aria-label="Thinking" className="dots" title="Choosing an action…">
              <i />
              <i />
              <i />
            </span>
          )}
          <div className="mat-stats">
            {player.poison_counters > 0 && (
              <span className="stat poison" title="Poison counters">
                ☠ {player.poison_counters}
              </span>
            )}
            {player.commander_damage
              .filter(damage => damage.damage > 0)
              .map(damage => {
                const fromName =
                  players.find(candidate => candidate.seat === damage.from_seat)?.player_name ??
                  `seat ${damage.from_seat}`
                return (
                  <span
                    className="stat cmdmg"
                    key={damage.from_seat}
                    title={`Commander damage from ${fromName}`}
                  >
                    <i style={{ background: seatColorVar(damage.from_seat) }} />
                    {damage.damage}
                  </span>
                )
              })}
          </div>
          <span className="life">{player.life}</span>
        </div>

        {visibleBubble && (
          <button
            className="thought"
            type="button"
            onBlur={() => onBubblePause(seat, false)}
            onClick={() => onOpenThoughts(seat)}
            onFocus={() => onBubblePause(seat, true)}
            onMouseEnter={() => onBubblePause(seat, true)}
            onMouseLeave={() => onBubblePause(seat, false)}
          >
            <span className="trail-dot" />
            <span className="text">
              {visibleBubble.count > 1 && (
                <span className="new-count">{visibleBubble.count} new</span>
              )}
              <ProseText players={players} text={visibleBubble.thought.text} />
            </span>
            <span className="bubble-stamp">{bubbleStamp}</span>
          </button>
        )}

        {showSpeech && latestMessage && (
          <button className="speech-bubble" type="button" onClick={onOpenTalk}>
            <span className="text">
              <ProseText players={players} text={latestMessage.text} />
            </span>
            <span className="bubble-stamp">
              {roundTurnLabel(latestMessage)} · {phaseLabel(latestMessage.phase)} ·{' '}
              {formatClock(latestMessage.created_at)}
            </span>
          </button>
        )}

        {grouped.nonLands.length > 0 && (
          <div className="board">
            {grouped.nonLands.map((group, index) => {
              const attachments = attachmentsByHost.get(group.card.object_id) ?? []
              return group.count === 1 && attachments.length > 0 ? (
                <CardStackTile
                  attachments={attachments}
                  card={group.card}
                  key={`${group.card.object_id}-${index}`}
                  onOpen={(card, count, attachmentCards) =>
                    onOpenCard(card, count, attachmentCards)
                  }
                />
              ) : (
                <CardTile
                  card={group.card}
                  count={group.count}
                  key={`${group.card.object_id}-${index}`}
                  onOpen={onOpenCard}
                />
              )
            })}
          </div>
        )}
        {!hasBoard && <div className="empty-slot">No permanents</div>}

        <div className="mat-foot">
          {grouped.lands.length > 0 && (
            <div className="board lands">
              {grouped.lands.map((group, index) => {
                const attachments = attachmentsByHost.get(group.card.object_id) ?? []
                return group.count === 1 && attachments.length > 0 ? (
                  <CardStackTile
                    attachments={attachments}
                    card={group.card}
                    key={`${group.card.object_id}-${index}`}
                    onOpen={(card, count, attachmentCards) =>
                      onOpenCard(card, count, attachmentCards)
                    }
                  />
                ) : (
                  <CardTile
                    card={group.card}
                    count={group.count}
                    key={`${group.card.object_id}-${index}`}
                    onOpen={onOpenCard}
                  />
                )
              })}
            </div>
          )}
          {hand.length > 0 && (
            <div className="hand">
              <span className="label">Hand</span>
              {hand.map(card => (
                <button
                  aria-label={card.name}
                  className="mini"
                  key={card.object_id}
                  title={card.name}
                  type="button"
                  onClick={() => onOpenCard(card)}
                >
                  <CardArt faceDown={card.face_down} name={card.name} />
                </button>
              ))}
            </div>
          )}
          {hidden === undefined && player.hand_size > 0 && (
            <div className="hand">
              <span className="label">Hand</span>
              <span className="more">{player.hand_size} hidden</span>
            </div>
          )}
        </div>
      </div>

      <div className="mat-rail right">
        {player.command_zone.map(card => (
          <ZonePile
            cards={[card]}
            key={card.object_id}
            kind="command"
            tax={card.command_tax > 0 ? card.command_tax : undefined}
            onOpen={() =>
              onOpenZone(
                seat,
                'command',
                player.command_zone,
                `${player.player_name} · Command zone`,
              )
            }
          />
        ))}
      </div>
    </section>
  )
}
