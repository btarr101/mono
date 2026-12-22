import { api } from './client'
import { isGameStateView } from './guards'
import type {
  CreateGameRequest,
  CreateGameStatus,
  GameDetail,
  GameListPage,
  GameStateView,
  HandoffResponse,
  HistoryPage,
  MessagePage,
  ResumeStatus,
} from './types'

export const fetchGames = (offset = 0, limit = 20) =>
  api.get('games', { searchParams: { offset, limit } }).json<GameListPage>()

export const fetchGameMetadata = (gameId: string) => api.get(`games/${gameId}`).json<GameDetail>()

export const watchGame = (gameId: string) =>
  api.post(`games/${gameId}/watch`).json<{ ok: boolean }>()

export const fetchGameState = async (gameId: string): Promise<GameStateView> => {
  const value = await api.get(`games/${gameId}/state`).json<unknown>()
  if (!isGameStateView(value)) throw new Error('The server returned an invalid game state.')
  return value
}

export const fetchGameHistory = (gameId: string, offset = 0, limit = 200) =>
  api.get(`games/${gameId}/history`, { searchParams: { offset, limit } }).json<HistoryPage>()

export const fetchGameMessages = (gameId: string, after?: number, limit = 200) =>
  api
    .get(`games/${gameId}/messages`, {
      searchParams: after === undefined ? { limit } : { after, limit },
    })
    .json<MessagePage>()

export const createGame = (body: CreateGameRequest) =>
  api.post('games', { json: body }).json<CreateGameStatus>()

export const fetchCreateStatus = (gameId: string) =>
  api.get(`games/${gameId}/creation`).json<CreateGameStatus>()

export const endGame = (gameId: string) =>
  api.post(`games/${gameId}/admin/end`).json<{ ok: boolean }>()

export const clearMessageRound = (gameId: string) =>
  api
    .post(`games/${gameId}/admin/clear-message-round`)
    .json<{ ok: boolean; cleared_round_id: string | null }>()

export const fetchResumeStatus = (gameId: string) =>
  api.get(`games/${gameId}/resume`).json<ResumeStatus>()

export const startResume = (gameId: string) =>
  api.post(`games/${gameId}/resume`).json<ResumeStatus>()

export const fetchHandoff = (gameId: string) =>
  api.get(`games/${gameId}/admin/handoff`).json<HandoffResponse>()
