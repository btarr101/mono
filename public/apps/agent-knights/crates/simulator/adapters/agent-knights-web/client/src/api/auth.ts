import { api, parseResponse } from './client'
import { isAuthMe, isOkResponse } from './guards'
import type { AuthMe } from './types'

export const fetchAuthMe = async (): Promise<AuthMe> =>
  parseResponse(await api.get('auth/me').json<unknown>(), isAuthMe, 'auth session')

export const loginAdmin = async (username: string, password: string): Promise<AuthMe> =>
  parseResponse(
    await api.post('auth/login', { json: { username, password } }).json<unknown>(),
    isAuthMe,
    'login response',
  )

export const logoutAdmin = async () =>
  parseResponse(await api.post('auth/logout').json<unknown>(), isOkResponse, 'logout response')
