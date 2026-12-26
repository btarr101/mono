import { Badge, Tooltip } from '@mantine/core'
import type { CSSProperties } from 'react'
import { useMemo } from 'react'

import type { FullPlayerHiddenState, GameObjectView, PublicPlayerState } from '../api/types'
import { useNarration } from '../audio/narration-context'
import { seatAvatar, seatColorVar } from '../brand'
import { BubbleCloseButton } from '../components/BubbleCloseButton'
import { CardArt } from '../components/CardArt'
import { CardTile } from '../components/CardTile'
import { ProseText } from '../components/ProseText'
import { type PileKind, ZonePile } from '../components/ZonePile'
import type { TalkBubble } from '../hooks/useTalkBubbles'
import type { ThoughtBubble } from '../hooks/useThoughts'
import { CardStackTile } from './CardStackTile'
import {
  formatClock,
  groupBoard,
  phaseLabel,
  playerDisplayName,
  roundTurnLabel,
} from './game-format'
import { ScrollFade } from './ScrollFade'

interface SeatMatProps {
  seat: number
  player: PublicPlayerState
  cards: GameObjectView[]
  hidden: FullPlayerHiddenState | undefined
  isActiveTurn: boolean
  attachmentsByHost: Map<number, GameObjectView[]>
  pendingSeat: number | null
  bubble: ThoughtBubble | undefined
  bubbleStamp: string
  talkBubble: TalkBubble | undefined
  players: PublicPlayerState[]
  onOpenThoughts: (seat: number) => void
  onOpenCard: (card: GameObjectView, count?: number) => void
  onOpenZone: (seat: number, kind: PileKind | 'hand') => void
  onOpenTalk: () => void
  onBubblePause: (seat: number, paused: boolean) => void
  onTalkBubblePause: (seat: number, paused: boolean) => void
  onDismissThought: (seat: number) => void
  onDismissTalk: (seat: number) => void
}

export const SeatMat = ({
  seat,
  player,
  cards,
  hidden,
  isActiveTurn,
  attachmentsByHost,
  pendingSeat,
  bubble,
  bubbleStamp,
  talkBubble,
  players,
  onOpenThoughts,
  onOpenCard,
  onOpenZone,
  onOpenTalk,
  onBubblePause,
  onTalkBubblePause,
  onDismissThought,
  onDismissTalk,
}: SeatMatProps) => {
  const narration = useNarration()
  const grouped = useMemo(() => groupBoard(cards), [cards])
  const hand = hidden?.hand ?? []
  const handSpread = hand.length > 1 ? Math.min(42, (hand.length - 1) * 6) : 0
  const handAngle = (index: number) =>
    hand.length > 1 ? -handSpread / 2 + (handSpread * index) / (hand.length - 1) : 0
  const library = hidden?.library ?? []
  const libraryCount = hidden ? library.length : player.library_size
  const thinking = pendingSeat === seat
  const talkVisible = talkBubble?.visible === true
  const thoughtVisible = bubble?.visible === true
  const talkSpeaking = narration.speakingMessageId === talkBubble?.message.message_id
  const handState: 'cards' | 'hidden' | 'empty' =
    hand.length > 0 ? 'cards' : hidden === undefined && player.hand_size > 0 ? 'hidden' : 'empty'
  const openCommandZone = () => onOpenZone(seat, 'command')

  return (
    <section
      aria-label={`${player.player_name}'s board${player.eliminated ? ' (defeated)' : ''}`}
      className={`mat mat-${seat}${isActiveTurn ? ' active' : ''}${player.eliminated ? ' eliminated' : ''}`}
      style={{ '--accent': seatColorVar(seat) } as CSSProperties}
    >
      <div className="mat-rail">
        <ZonePile count={libraryCount} kind="library" onOpen={() => onOpenZone(seat, 'library')} />
        <ZonePile
          cards={player.graveyard}
          count={player.graveyard.length}
          kind="graveyard"
          onOpen={() => onOpenZone(seat, 'graveyard')}
        />
        <ZonePile
          cards={player.exile}
          count={player.exile.length}
          kind="exile"
          onOpen={() => onOpenZone(seat, 'exile')}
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
            <Tooltip withArrow label="Choosing an action…">
              <span aria-label="Thinking" className="dots">
                <i />
                <i />
                <i />
              </span>
            </Tooltip>
          )}
          <div className="mat-stats">
            {player.eliminated && (
              <Badge color="danger" size="xs" tt="uppercase" variant="outline">
                Defeated
              </Badge>
            )}
            {player.poison_counters > 0 && (
              <Tooltip
                multiline
                withArrow
                label={`Poison counters: ${player.poison_counters}. A player loses the game at 10 poison counters.`}
                maw={260}
              >
                <span
                  aria-label={`Poison counters: ${player.poison_counters}`}
                  className="stat poison"
                >
                  ☠ {player.poison_counters}
                </span>
              </Tooltip>
            )}
            {player.commander_damage
              .filter(damage => damage.damage > 0)
              .map(damage => {
                const fromName = playerDisplayName(players, damage.from_seat)
                return (
                  <Tooltip
                    multiline
                    withArrow
                    key={damage.from_seat}
                    label={`Commander damage from ${fromName}: ${damage.damage}. A player loses the game at 21 commander damage from a single commander.`}
                    maw={280}
                  >
                    <span
                      aria-label={`Commander damage from ${fromName}: ${damage.damage}`}
                      className="stat cmdmg"
                    >
                      <i style={{ background: seatColorVar(damage.from_seat) }} />
                      {damage.damage}
                    </span>
                  </Tooltip>
                )
              })}
          </div>
          <span className="life">{player.life}</span>
        </div>

        {(bubble || talkBubble) && (
          <div className="mat-bubble-layer">
            {talkBubble && (
              <div
                aria-hidden={!talkVisible}
                className={`speech-bubble${talkVisible ? ' visible' : ''}${
                  talkSpeaking ? ' speaking' : ''
                }`}
                inert={!talkVisible}
                onMouseEnter={() => onTalkBubblePause(seat, true)}
                onMouseLeave={() => onTalkBubblePause(seat, false)}
              >
                <button
                  aria-label={`View ${talkBubble.message.player_name}'s table talk`}
                  className="bubble-open"
                  tabIndex={talkVisible ? 0 : -1}
                  type="button"
                  onBlur={() => onTalkBubblePause(seat, false)}
                  onClick={onOpenTalk}
                  onFocus={() => onTalkBubblePause(seat, true)}
                >
                  <span className="text">
                    <ProseText players={players} text={talkBubble.message.text} />
                  </span>
                  <span className="bubble-stamp">
                    {talkSpeaking && <span className="speaking-flag">Speaking now</span>}
                    {roundTurnLabel(talkBubble.message)} · {phaseLabel(talkBubble.message.phase)} ·{' '}
                    {formatClock(talkBubble.message.created_at)}
                  </span>
                </button>
                <BubbleCloseButton
                  label={`Dismiss ${talkBubble.message.player_name}'s message`}
                  onClick={() => onDismissTalk(seat)}
                />
              </div>
            )}

            {bubble && (
              <div
                aria-hidden={!thoughtVisible}
                className={`thought${thoughtVisible ? ' visible' : ''}`}
                inert={!thoughtVisible}
                onMouseEnter={() => onBubblePause(seat, true)}
                onMouseLeave={() => onBubblePause(seat, false)}
              >
                <span className="trail-dot" />
                <button
                  aria-label={`View ${player.player_name}'s thoughts`}
                  className="bubble-open"
                  tabIndex={thoughtVisible ? 0 : -1}
                  type="button"
                  onBlur={() => onBubblePause(seat, false)}
                  onClick={() => onOpenThoughts(seat)}
                  onFocus={() => onBubblePause(seat, true)}
                >
                  <span className="text">
                    {bubble.count > 1 && <span className="new-count">{bubble.count} new</span>}
                    <ProseText players={players} text={bubble.thought.text} />
                  </span>
                  <span className="bubble-stamp">{bubbleStamp}</span>
                </button>
                <BubbleCloseButton
                  label={`Dismiss ${player.player_name}'s thought`}
                  onClick={() => onDismissThought(seat)}
                />
              </div>
            )}
          </div>
        )}

        <ScrollFade className="board" label="permanents">
          {grouped.nonLands.length === 0 ? (
            <div className="empty-slot">
              {player.eliminated ? 'Defeated — board cleared' : 'No permanents'}
            </div>
          ) : (
            grouped.nonLands.map((group, index) => {
              const attachments = attachmentsByHost.get(group.card.object_id) ?? []
              return group.count === 1 && attachments.length > 0 ? (
                <CardStackTile
                  attachments={attachments}
                  card={group.card}
                  key={`${group.card.object_id}-${index}`}
                  onOpen={onOpenCard}
                />
              ) : (
                <CardTile
                  card={group.card}
                  count={group.count}
                  key={`${group.card.object_id}-${index}`}
                  onOpen={onOpenCard}
                />
              )
            })
          )}
        </ScrollFade>

        <div className="mat-foot">
          {grouped.lands.length > 0 && (
            <ScrollFade className="board lands" label="lands">
              {grouped.lands.map((group, index) => {
                const attachments = attachmentsByHost.get(group.card.object_id) ?? []
                return group.count === 1 && attachments.length > 0 ? (
                  <CardStackTile
                    attachments={attachments}
                    card={group.card}
                    key={`${group.card.object_id}-${index}`}
                    onOpen={onOpenCard}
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
            </ScrollFade>
          )}
          {handState === 'cards' && (
            <ScrollFade
              className="hand"
              frameClassName="scroll-frame-hand"
              label="hand"
              style={{ '--hand-fan': hand.length > 1 ? handSpread / 42 : 0 } as CSSProperties}
            >
              <span className="label">Hand</span>
              {hand.map((card, index) => (
                <button
                  aria-label={card.name}
                  className="mini"
                  key={card.object_id}
                  style={
                    {
                      '--fan-angle': `${handAngle(index)}deg`,
                      '--hand-order': index + 1,
                    } as CSSProperties
                  }
                  title={card.name}
                  type="button"
                  onClick={() => onOpenCard(card)}
                >
                  <CardArt faceDown={card.face_down} name={card.name} />
                </button>
              ))}
            </ScrollFade>
          )}
          {handState === 'hidden' && (
            <div className="hand">
              <span className="label">Hand</span>
              <span className="more">{player.hand_size} hidden</span>
            </div>
          )}
          {handState === 'empty' && (
            <div className="hand hand-empty">
              <span className="label">Hand</span>
              <span className="more">Empty</span>
            </div>
          )}
        </div>
      </div>

      <div className="mat-rail right">
        {player.command_zone.length === 0 ? (
          <ZonePile cards={player.command_zone} kind="command" onOpen={openCommandZone} />
        ) : (
          player.command_zone.map(card => (
            <ZonePile
              cards={[card]}
              key={card.object_id}
              kind="command"
              tax={card.command_tax > 0 ? card.command_tax : undefined}
              onOpen={openCommandZone}
            />
          ))
        )}
      </div>
    </section>
  )
}
