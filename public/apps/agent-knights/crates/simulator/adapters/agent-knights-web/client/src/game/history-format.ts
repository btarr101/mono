import type { HistoryEventCategory, HistoryPayload, PublicPlayerState } from '../api/types'
import { playerDisplayName } from './game-format'

export type GameHistoryPayload = Extract<HistoryPayload, { type: 'game' }>

type NamedPlayer = Pick<PublicPlayerState, 'seat' | 'player_name'>

export const isPlayHistoryEvent = (category: HistoryEventCategory): boolean => {
  switch (category) {
    case 'spell':
    case 'land':
    case 'combat':
    case 'damage':
    case 'life':
    case 'permanent':
    case 'card':
    case 'counter':
    case 'target':
    case 'other':
      return true
    case 'ability':
    case 'resource':
    case 'phase':
    case 'engine':
      return false
  }
}

export const historyKindLabel = (kind: string) => {
  const spaced = kind.replace(/([a-z])([A-Z])/g, '$1 $2').replace(/[_-]+/g, ' ')
  return spaced.charAt(0).toUpperCase() + spaced.slice(1)
}

const capitalize = (value: string) => value.charAt(0).toUpperCase() + value.slice(1)

const withSubject = (subject: string | null, rest: string) =>
  subject ? `${subject} ${rest}` : capitalize(rest)

const lifeSuffix = (life: number | null) => (life === null ? '' : ` (→ ${life})`)

const cleanSummary = (payload: GameHistoryPayload) => {
  const prefix = `${payload.kind}: `
  const raw = payload.summary.startsWith(prefix)
    ? payload.summary.slice(prefix.length)
    : payload.summary
  const match = /^(.*) \(([^()]*)\)$/.exec(raw)
  const first = match?.[1]
  const second = match?.[2]
  const deduped = first !== undefined && first === second ? first : raw
  const trimmed = deduped.trim()
  return trimmed.length > 0 ? trimmed : historyKindLabel(payload.kind)
}

export const describeHistoryEvent = (
  payload: GameHistoryPayload,
  players: ReadonlyArray<NamedPlayer>,
): { text: string; cards: Array<string | null> } => {
  const actor = payload.actor === null ? null : playerDisplayName(players, payload.actor)
  const object = payload.object?.trim() || null
  const source = payload.source?.trim() || null
  const amount = payload.amount ?? null
  const life = payload.life ?? null
  const cards = [object, source]
  const countLabel = (singular: string, plural: string) =>
    amount === null ? null : `${amount} ${amount === 1 ? singular : plural}`
  const amountText = (unit: string) => (amount === null ? unit : `${amount} ${unit}`)

  const text = (() => {
    switch (payload.kind) {
      case 'SpellCast':
        return withSubject(actor, `casts ${object ?? source ?? 'a spell'}`)
      case 'SpellResolved':
        return `${object ?? source ?? 'A spell'} resolves`
      case 'SpellCountered':
        return `${object ?? source ?? 'A spell'} is countered`
      case 'SpellCopied':
        return withSubject(actor, `copies ${object ?? source ?? 'a spell'}`)
      case 'LandPlayed':
        return withSubject(actor, `plays ${object ?? source ?? 'a land'}`)
      case 'StackObjectAdded':
        return `${object ?? source ?? 'An object'} goes on the stack`
      case 'AbilityActivated':
        return withSubject(actor, `activates ${object ?? source ?? 'an ability'}`)
      case 'AbilityTriggered':
        return `${object ?? source ?? 'An ability'} triggers`
      case 'CreatureAttacked':
        return `${object ?? actor ?? 'A creature'} attacks`
      case 'CreatureAttackedAndUnblocked':
        return `${object ?? actor ?? 'A creature'} attacks unblocked`
      case 'CreatureBlocked':
        return `${object ?? 'A creature'} blocks`
      case 'CreatureBecameBlocked':
        return `${object ?? 'A creature'} is blocked`
      case 'PlayerAttackDeclaration':
        return withSubject(actor ?? 'A player', 'declares attackers')
      case 'Damage': {
        // actor comes from DamageEvent::player(), which is the victim for player
        // damage; only object/source can safely be named as the dealer here.
        const dealer = object ?? source
        return dealer
          ? `${dealer} deals ${amountText('damage')}`
          : `${capitalize(amountText('damage'))} dealt`
      }
      case 'DamagePrevented':
        return `${capitalize(amountText('damage'))} prevented`
      case 'LifeLoss':
        return `${withSubject(actor, `loses ${amountText('life')}`)}${lifeSuffix(life)}`
      case 'LifeGain':
        return `${withSubject(actor, `gains ${amountText('life')}`)}${lifeSuffix(life)}`
      case 'LifePaid':
        return `${withSubject(actor, `pays ${amountText('life')}`)}${lifeSuffix(life)}`
      case 'PlayerLosesGame':
        return withSubject(actor ?? 'A player', 'loses the game')
      case 'Destroy':
        return `${object ?? source ?? 'A permanent'} is destroyed`
      case 'Sacrifice':
        return withSubject(actor, `sacrifices ${object ?? source ?? 'a permanent'}`)
      case 'Discard':
      case 'CardDiscarded':
        return withSubject(actor, `discards ${object ?? 'a card'}`)
      case 'PutCounters': {
        const counters = countLabel('counter', 'counters') ?? 'counters'
        return withSubject(actor, object ? `puts ${counters} on ${object}` : `adds ${counters}`)
      }
      case 'RemoveCounters': {
        const counters = countLabel('counter', 'counters') ?? 'counters'
        return withSubject(
          actor,
          object ? `removes ${counters} from ${object}` : `removes ${counters}`,
        )
      }
      case 'MoveCounters':
        return withSubject(actor, `moves counters${object ? ` to ${object}` : ''}`)
      case 'CounterPlaced':
        return `${object ?? 'A permanent'} gets ${countLabel('counter', 'counters') ?? 'a counter'}`
      case 'BecomesTargeted':
        return `${object ?? source ?? 'A permanent'} becomes a target${source && source !== object ? ` of ${source}` : ''}`
      case 'EnterBattlefield':
        return `${object ?? source ?? 'A permanent'} enters the battlefield`
      case 'ObjectLeavesGame':
        return `${object ?? source ?? 'A permanent'} leaves the game`
      case 'CreateTokens':
        return withSubject(actor, `creates ${object ?? 'tokens'}`)
      case 'SearchLibrary':
        return withSubject(actor ?? 'A player', 'searches their library')
      case 'ShuffleLibrary':
        return withSubject(actor ?? 'A player', 'shuffles their library')
      case 'ControlChanged':
        return withSubject(actor, `gains control of ${object ?? source ?? 'a permanent'}`)
      case 'TurnedFaceUp':
        return `${object ?? 'A card'} is turned face up`
      case 'Transformed':
        return `${object ?? 'A permanent'} transforms`
      case 'Converted':
        return `${object ?? 'A permanent'} converts`
      case 'CardRevealed':
        return withSubject(actor, `reveals ${object ?? 'a card'}`)
      case 'CardMilled':
        return withSubject(actor, `mills ${object ?? countLabel('card', 'cards') ?? 'a card'}`)
      case 'Draw':
      case 'CardsDrawn':
        return withSubject(actor, `draws ${object ?? countLabel('card', 'cards') ?? 'a card'}`)
      case 'ZoneChange':
        return `${object ?? source ?? 'A card'} changes zones`
      case 'PermanentTapped':
      case 'BecomeTapped':
        return `${object ?? source ?? 'A permanent'} is tapped`
      case 'PermanentUntapped':
      case 'BecomeUntapped':
        return `${object ?? source ?? 'A permanent'} untaps`
      case 'ManaAdded':
        return `${object ?? source ?? 'A source'} produces mana`
      case 'ManaSpent':
        return `Mana spent from ${object ?? source ?? 'a source'}`
      case 'ManaLost':
        return 'Unspent mana empties'
      case 'BeginningOfUpkeep':
        return 'Upkeep begins'
      case 'BeginningOfDrawStep':
        return 'Draw step begins'
      case 'BeginningOfPrecombatMainPhase':
        return 'Precombat main begins'
      case 'BeginningOfCombat':
        return 'Combat begins'
      case 'BeginningOfDeclareAttackersStep':
        return 'Declare attackers step'
      case 'EndOfCombat':
        return 'Combat ends'
      case 'BeginningOfPostcombatMainPhase':
        return 'Postcombat main begins'
      case 'BeginningOfEndStep':
        return 'End step begins'
      case 'BeginningOfCleanupStep':
        return 'Cleanup step'
      case 'PermanentsUntapStep':
        return 'Untap step'
      case 'BecomesMonstrous':
        return `${object ?? 'A creature'} becomes monstrous`
      case 'Mutated':
        return `${object ?? 'A creature'} mutates`
      case 'DieRolled':
        return 'Die rolled'
      case 'CoinFlipped':
        return 'Coin flipped'
      case 'DayNightChanged':
        return 'Day/night changes'
      case 'PlayersFinishedVoting':
        return 'Voting finishes'
      case 'GiftGiven':
        return withSubject(actor, 'gives a gift')
      case 'ChapterAbilityResolved':
        return `${object ?? source ?? 'A saga chapter'} resolves`
      case 'DungeonRoomEntered':
        return withSubject(actor, `enters ${object ?? 'a dungeon room'}`)
      case 'MonarchChanged':
        return withSubject(actor, 'becomes the monarch')
      default: {
        const label = historyKindLabel(payload.kind)
        const cleaned = cleanSummary(payload)
        return cleaned === label || cleaned === payload.kind ? label : `${label}: ${cleaned}`
      }
    }
  })()

  return { text, cards }
}
