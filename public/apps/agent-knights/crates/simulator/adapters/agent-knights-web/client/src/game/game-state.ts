import type {
  FullGameState,
  FullPlayerHiddenState,
  GameObjectView,
  GameStateView,
  PendingGameAction,
  PublicGameState,
  PublicPlayerState,
} from '../api/types'
import type { PileKind } from '../components/ZonePile'
import type { GameTab } from './BottomBar'
import { playerDisplayName } from './game-format'

export interface ResolvedGameState {
  publicState: PublicGameState
  fullState: FullGameState | null
  pendingAction: PendingGameAction | null
}

export const resolveGameState = (view: GameStateView | undefined): ResolvedGameState | null => {
  if (!view) return null
  switch (view.view) {
    case 'full':
      return {
        publicState: view.state.public,
        fullState: view.state,
        pendingAction: view.state.pending_game_action,
      }
    case 'seat':
      return {
        publicState: view.state.public,
        fullState: null,
        pendingAction: view.state.pending_game_action,
      }
    case 'public':
      return { publicState: view.state, fullState: null, pendingAction: null }
    default: {
      const exhaustive: never = view
      return exhaustive
    }
  }
}

export const buildHiddenBySeat = (fullState: FullGameState | null) => {
  const hiddenBySeat = new Map<number, FullPlayerHiddenState>()
  for (const hidden of fullState?.hidden ?? []) hiddenBySeat.set(hidden.seat, hidden)
  return hiddenBySeat
}

export const buildObjectsById = (
  publicState: PublicGameState | null,
  fullState: FullGameState | null,
) => {
  const objects = new Map<number, GameObjectView>()
  const addCard = (card: GameObjectView) => objects.set(card.object_id, card)
  publicState?.battlefield.forEach(addCard)
  publicState?.players.forEach(player => {
    player.graveyard.forEach(addCard)
    player.exile.forEach(addCard)
    player.command_zone.forEach(addCard)
  })
  fullState?.hidden.forEach(hidden => {
    hidden.hand.forEach(addCard)
    hidden.library.forEach(addCard)
  })
  return objects
}

export type ZoneSheetKind = PileKind | 'hand'

export type GameSheetState =
  | null
  | { kind: 'thoughts'; seat: number | null }
  | { kind: 'stack' }
  | { kind: 'talk' }
  | { kind: 'history' }
  | { kind: 'admin' }
  | { kind: 'pending' }
  | { kind: 'card'; objectId: number; count?: number }
  | { kind: 'zone'; seat: number; zone: ZoneSheetKind }

export const gameTabForSheet = (sheet: GameSheetState): GameTab => {
  if (!sheet) return 'table'
  switch (sheet.kind) {
    case 'talk':
      return 'talk'
    case 'history':
      return 'history'
    case 'thoughts':
    case 'stack':
    case 'admin':
    case 'pending':
    case 'card':
    case 'zone':
      return 'table'
    default: {
      const exhaustive: never = sheet
      return exhaustive
    }
  }
}

export interface ZoneSheetInfo {
  title: string
  subtitle?: string
  cards: GameObjectView[]
  emptyText: string
}

const NO_CARDS: GameObjectView[] = []

export const resolveZoneSheet = (
  players: PublicPlayerState[],
  fullState: FullGameState | null,
  seat: number,
  zone: ZoneSheetKind,
): ZoneSheetInfo => {
  const player = players.find(candidate => candidate.seat === seat)
  const name = playerDisplayName(players, seat)
  const hidden = fullState?.hidden.find(candidate => candidate.seat === seat)
  const emptyText = 'No cards in this zone yet.'

  switch (zone) {
    case 'library':
      return {
        title: `${name} · Library (top to bottom)`,
        subtitle: 'Face-down pile — omniscient view lists the library top to bottom.',
        cards: hidden?.library ?? NO_CARDS,
        emptyText,
      }
    case 'graveyard':
      return {
        title: `${name} · Graveyard`,
        cards: player?.graveyard ?? NO_CARDS,
        emptyText,
      }
    case 'exile':
      return {
        title: `${name} · Exile`,
        cards: player?.exile ?? NO_CARDS,
        emptyText,
      }
    case 'command':
      return {
        title: `${name} · Command zone`,
        cards: player?.command_zone ?? NO_CARDS,
        emptyText,
      }
    case 'hand':
      return {
        title: `${name} · Hand`,
        subtitle: 'Omniscient spectator view.',
        cards: hidden?.hand ?? NO_CARDS,
        emptyText,
      }
    default: {
      const exhaustive: never = zone
      return exhaustive
    }
  }
}

export const attachmentsForObject = (publicState: PublicGameState, objectId: number) =>
  publicState.battlefield.filter(
    card => card.attached_to?.kind === 'object' && card.attached_to.object_id === objectId,
  )
