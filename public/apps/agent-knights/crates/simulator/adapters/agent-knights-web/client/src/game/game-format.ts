import type {
  GameObjectView,
  GameStatus,
  HistoryEvent,
  PublicGameState,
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

export const groupCards = (cards: GameObjectView[]): GroupedCard[] => {
  const groups = new Map<string, GroupedCard>()
  for (const card of cards) {
    const key = `${card.name}|${card.controller}|${card.tapped}|${card.face_down}|${card.is_commander}`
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
  if (entries.length === 0) return null
  const [name, value] = entries[0]!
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

export const seatPlayer = (state: PublicGameState, seat: number) =>
  state.players.find(player => player.seat === seat)

export const thoughtStamp = (thought: ThoughtRecord, events: HistoryEvent[]) => {
  let context: { round: number; turn: number } | null = null
  for (const event of events) {
    if (event.seq > thought.seq) break
    if (event.payload.type === 'game') {
      context = { round: event.payload.round, turn: event.payload.turn }
    }
  }
  const clock = formatClock(thought.created_at)
  return context ? `${roundTurnLabel(context)} · ${clock}` : clock
}

export const manaColor = (color: string) => {
  switch (color.toUpperCase()) {
    case 'W':
      return '#F8E7B9'
    case 'U':
      return '#A5CAF0'
    case 'B':
      return '#A0A0A0'
    case 'R':
      return '#E8A38F'
    case 'G':
      return '#A9D5A0'
    default:
      return '#9B978C'
  }
}
