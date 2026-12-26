import type {
  AttackTargetView,
  CreatePhase,
  GameObjectView,
  GameStatus,
  HistoryEvent,
  PublicGameState,
  TableTalkModeRequest,
  TargetView,
  ThoughtRecord,
} from '../api/types'

const phaseLabels: Record<string, string> = {
  beginning: 'Beginning',
  'beginning phase': 'Beginning',
  first_main: 'Precombat Main',
  'first main phase': 'Precombat Main',
  main1: 'Precombat Main',
  precombat_main: 'Precombat Main',
  combat: 'Combat',
  'combat phase': 'Combat',
  next_main: 'Postcombat Main',
  'second main phase': 'Postcombat Main',
  main2: 'Postcombat Main',
  postcombat_main: 'Postcombat Main',
  ending: 'Ending',
  'ending phase': 'Ending',
  setup: 'Setup',
}

const titleCase = (value: string) => value.replace(/\b([a-z])/g, letter => letter.toUpperCase())

export const phaseLabel = (phase: string | null | undefined, step?: string | null) => {
  if (step) {
    const cleaned = step.replace(/\s+(step|phase)$/i, '')
    if (cleaned) return titleCase(cleaned)
  }
  if (!phase) return 'Setup'
  return phaseLabels[phase] ?? titleCase(phase.replace(/\s+(step|phase)$/i, ''))
}

export const turnLabel = (state: {
  round: number
  turn: number
  phase: string
  step?: string | null
}) => `Round ${state.round} · Turn ${state.turn} · ${phaseLabel(state.phase, state.step)}`

export const roundTurnLabel = (state: { round: number; turn: number }) =>
  `Round ${state.round} · Turn ${state.turn}`

export const statusLabel = (status: GameStatus) => {
  switch (status) {
    case 'running':
      return 'Live'
    case 'finished':
      return 'Finished'
    case 'aborted':
      return 'Aborted'
  }
}

export const tableTalkModes: ReadonlyArray<{
  value: TableTalkModeRequest['table_talk']
  label: string
}> = [
  { value: 'off', label: 'Off' },
  { value: 'turn_start', label: 'Turn start' },
  { value: 'round_boundary', label: 'Round boundary' },
  { value: 'significant_event', label: 'Significant event' },
]

export const parseTableTalkMode = (value: string | null): TableTalkModeRequest['table_talk'] =>
  tableTalkModes.find(option => option.value === value)?.value ?? 'round_boundary'

export const createPhaseLabel = (phase: CreatePhase): string => {
  switch (phase) {
    case 'resolving_decks':
      return 'Resolving decks'
    case 'loading_cards':
      return 'Loading cards'
    case 'validating_decks':
      return 'Validating decks'
    case 'starting_engine':
      return 'Starting engine'
    case 'ready':
      return 'Ready'
    case 'failed':
      return 'Failed'
  }
}

export const formatClock = (iso: string | null | undefined) => {
  if (!iso) return ''
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false })
}

export const formatDateTime = (iso: string | null | undefined) => {
  if (!iso) return ''
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  return date.toLocaleString([], {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  })
}

export const isLand = (card: GameObjectView) => /\bland\b/i.test(card.type_line)

const typeRank = (card: GameObjectView) => {
  const type = card.type_line.toLowerCase()
  if (type.includes('creature')) return 0
  if (type.includes('planeswalker')) return 1
  if (type.includes('artifact')) return 2
  if (type.includes('enchantment')) return 3
  if (type.includes('battle')) return 4
  return 5
}

export interface GroupedCard {
  card: GameObjectView
  count: number
  cards: GameObjectView[]
}

const cardGroupKey = (card: GameObjectView) => {
  const counters = Object.entries(card.counters)
    .filter(([, count]) => count > 0)
    .sort(([left], [right]) => left.localeCompare(right))
    .map(([name, count]) => `${name}:${count}`)
    .join(',')
  const attachedTo =
    card.attached_to === null
      ? ''
      : card.attached_to.kind === 'object'
        ? `object:${card.attached_to.object_id}`
        : `player:${card.attached_to.seat}`
  return [
    card.name,
    card.controller,
    card.tapped,
    card.face_down,
    card.is_commander,
    card.power ?? '',
    card.toughness ?? '',
    counters,
    card.buffs.join(','),
    card.attachments.join(','),
    attachedTo,
  ].join('|')
}

export const groupCards = (cards: GameObjectView[]): GroupedCard[] => {
  const groups = new Map<string, GroupedCard>()
  for (const card of cards) {
    const key = cardGroupKey(card)
    const existing = groups.get(key)
    if (existing) {
      existing.count += 1
      existing.cards.push(card)
    } else {
      groups.set(key, { card, count: 1, cards: [card] })
    }
  }
  return Array.from(groups.values())
}

export const groupBoard = (cards: GameObjectView[]) => {
  const nonLands = cards
    .filter(card => !isLand(card))
    .sort((left, right) => {
      const rank = typeRank(left) - typeRank(right)
      return rank !== 0 ? rank : left.name.localeCompare(right.name)
    })
  const lands = cards.filter(isLand).sort((left, right) => left.name.localeCompare(right.name))
  return {
    nonLands: groupCards(nonLands),
    lands: groupCards(lands),
  }
}

export const counterSummary = (counters: Record<string, number>) => {
  const entries = Object.entries(counters).filter(([, value]) => value > 0)
  if (entries.length === 0) return null
  const label = (name: string) => {
    const key = name.toLowerCase()
    if (key === '+1/+1') return '+1/+1'
    if (key === '-1/-1') return '-1/-1'
    return name
  }
  return entries.map(([name, value]) => `${label(name)} ×${value}`).join(' · ')
}

export const primaryCounterBadge = (counters: Record<string, number>) => {
  const entries = Object.entries(counters).filter(([, value]) => value > 0)
  const first = entries[0]
  if (!first) return null
  const [name, value] = first
  const key = name.toLowerCase()
  const label = key === '+1/+1' || key === '-1/-1' ? key : name
  return `${label} ×${value}`
}

export const activeSeatName = (state: PublicGameState) => {
  if (state.active_seat === null) return null
  return state.players.find(player => player.seat === state.active_seat)?.player_name ?? null
}

export const prioritySeatName = (state: PublicGameState) => {
  if (state.priority_seat === null) return null
  return state.players.find(player => player.seat === state.priority_seat)?.player_name ?? null
}

type NamedPlayer = { seat: number; player_name: string }

export const playerDisplayName = (
  players: ReadonlyArray<NamedPlayer>,
  seat: number,
  fallback?: string,
) => players.find(player => player.seat === seat)?.player_name ?? fallback ?? `seat ${seat}`

export const objectDisplayName = (
  objectNames: ReadonlyMap<number, string>,
  objectId: number,
  fallback?: string,
) => objectNames.get(objectId) ?? fallback ?? `object ${objectId}`

export const targetDisplayName = (
  target: TargetView | AttackTargetView,
  players: ReadonlyArray<NamedPlayer>,
  objectNames: ReadonlyMap<number, string>,
) => {
  switch (target.kind) {
    case 'player':
      return playerDisplayName(players, target.seat, target.name)
    case 'object':
    case 'planeswalker':
    case 'battle':
      return objectDisplayName(objectNames, target.object_id, target.name)
    default: {
      const exhaustive: never = target
      return exhaustive
    }
  }
}

interface ThoughtStampContext {
  seq: number
  round: number
  turn: number
}

export interface ThoughtStampIndex {
  contexts: ThoughtStampContext[]
}

export const buildThoughtStampIndex = (events: HistoryEvent[]): ThoughtStampIndex => {
  const contexts: ThoughtStampContext[] = []
  for (const event of events) {
    if (event.payload.type === 'game') {
      contexts.push({ seq: event.seq, round: event.payload.round, turn: event.payload.turn })
    }
  }
  contexts.sort((left, right) => left.seq - right.seq)
  return { contexts }
}

const findThoughtContext = (contexts: ThoughtStampContext[], seq: number) => {
  let low = 0
  let high = contexts.length - 1
  let match: ThoughtStampContext | null = null
  while (low <= high) {
    const middle = Math.floor((low + high) / 2)
    const candidate = contexts[middle]
    if (!candidate) break
    if (candidate.seq <= seq) {
      match = candidate
      low = middle + 1
    } else {
      high = middle - 1
    }
  }
  return match
}

export const thoughtStamp = (
  thought: Pick<ThoughtRecord, 'seq' | 'created_at'>,
  index: ThoughtStampIndex,
) => {
  const context = findThoughtContext(index.contexts, thought.seq)
  const clock = formatClock(thought.created_at)
  return context ? `${roundTurnLabel(context)} · ${clock}` : clock
}
