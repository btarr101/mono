import { api } from './client'
import type { AuthMe } from './types'

export const fetchAuthMe = () => api.get('auth/me').json<AuthMe>()

export const loginAdmin = (username: string, password: string) =>
  api.post('auth/login', { json: { username, password } }).json<AuthMe>()

export const logoutAdmin = () => api.post('auth/logout').json<{ ok: boolean }>()
