import { api, parseResponse } from './client'
import {
  isAdminGameSettings,
  isClearMessageRoundResponse,
  isCreateGameStatus,
  isGameDetail,
  isGameListPage,
  isGameStateView,
  isHandoffResponse,
  isHistoryPage,
  isMessagePage,
  isOkResponse,
  isPlaybackStatus,
  isResumeStatus,
} from './guards'
import type {
  AdminGameSettings,
  CreateGameRequest,
  CreateGameStatus,
  GameDetail,
  GameListPage,
  GameStateView,
  HandoffResponse,
  HistoryPage,
  MessagePage,
  PlaybackStatus,
  ResumeStatus,
  UpdateGameSettingsRequest,
} from './types'

export const fetchGames = async (offset = 0, limit = 20): Promise<GameListPage> =>
  parseResponse(
    await api.get('games', { searchParams: { offset, limit } }).json<unknown>(),
    isGameListPage,
    'game list',
  )

export const fetchGameMetadata = async (gameId: string): Promise<GameDetail> =>
  parseResponse(await api.get(`games/${gameId}`).json<unknown>(), isGameDetail, 'game metadata')

export const watchGame = async (gameId: string) =>
  parseResponse(
    await api.post(`games/${gameId}/watch`).json<unknown>(),
    isOkResponse,
    'watch response',
  )

export const fetchGameState = async (gameId: string): Promise<GameStateView> =>
  parseResponse(
    await api.get(`games/${gameId}/state`).json<unknown>(),
    isGameStateView,
    'game state',
  )

export const fetchGameHistory = async (
  gameId: string,
  offset = 0,
  limit = 200,
): Promise<HistoryPage> =>
  parseResponse(
    await api.get(`games/${gameId}/history`, { searchParams: { offset, limit } }).json<unknown>(),
    isHistoryPage,
    'game history',
  )

export const fetchGameMessages = async (
  gameId: string,
  after?: number,
  limit = 200,
): Promise<MessagePage> =>
  parseResponse(
    await api
      .get(`games/${gameId}/messages`, {
        searchParams: after === undefined ? { latest: 'true', limit } : { after, limit },
      })
      .json<unknown>(),
    isMessagePage,
    'game messages',
  )

export const createGame = async (body: CreateGameRequest): Promise<CreateGameStatus> =>
  parseResponse(
    await api.post('games', { json: body }).json<unknown>(),
    isCreateGameStatus,
    'create game response',
  )

export const fetchCreateStatus = async (gameId: string): Promise<CreateGameStatus> =>
  parseResponse(
    await api.get(`games/${gameId}/creation`).json<unknown>(),
    isCreateGameStatus,
    'create game status',
  )

export const endGame = async (gameId: string) =>
  parseResponse(
    await api.post(`games/${gameId}/admin/end`).json<unknown>(),
    isOkResponse,
    'end game response',
  )

export const clearMessageRound = async (gameId: string) =>
  parseResponse(
    await api.post(`games/${gameId}/admin/clear-message-round`).json<unknown>(),
    isClearMessageRoundResponse,
    'clear message round response',
  )

export const fetchGamePlayback = async (gameId: string): Promise<PlaybackStatus> =>
  parseResponse(
    await api.get(`games/${gameId}/playback`).json<unknown>(),
    isPlaybackStatus,
    'game playback',
  )

export const fetchPlaybackFrame = async (
  gameId: string,
  index: number,
): Promise<GameStateView> =>
  parseResponse(
    await api.get(`games/${gameId}/playback/frames/${index}`).json<unknown>(),
    isGameStateView,
    'playback frame',
  )

export const fetchResumeStatus = async (gameId: string): Promise<ResumeStatus> =>
  parseResponse(
    await api.get(`games/${gameId}/resume`).json<unknown>(),
    isResumeStatus,
    'resume status',
  )

export const startResume = async (gameId: string): Promise<ResumeStatus> =>
  parseResponse(
    await api.post(`games/${gameId}/resume`).json<unknown>(),
    isResumeStatus,
    'resume response',
  )

export const fetchHandoff = async (gameId: string): Promise<HandoffResponse> =>
  parseResponse(
    await api.get(`games/${gameId}/admin/handoff`).json<unknown>(),
    isHandoffResponse,
    'handoff response',
  )

export const fetchAdminGameSettings = async (gameId: string): Promise<AdminGameSettings> =>
  parseResponse(
    await api.get(`games/${gameId}/admin/settings`).json<unknown>(),
    isAdminGameSettings,
    'game settings',
  )

export const updateAdminGameSettings = async (
  gameId: string,
  body: UpdateGameSettingsRequest,
): Promise<AdminGameSettings> =>
  parseResponse(
    await api.post(`games/${gameId}/admin/settings`, { json: body }).json<unknown>(),
    isAdminGameSettings,
    'game settings update',
  )
