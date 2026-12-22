import { HTTPError } from 'ky'
import ky from 'ky'

const normalizeApiBase = (raw: string | undefined) => {
  const trimmed = (raw ?? '/api').trim().replace(/\/+$/, '')
  return trimmed || '/'
}

export const API_BASE_URL = normalizeApiBase(import.meta.env.VITE_API_BASE_URL)

export const apiUrl = (path: string) => {
  const normalizedPath = path.replace(/^\/+/, '')
  return API_BASE_URL === '/' ? `/${normalizedPath}` : `${API_BASE_URL}/${normalizedPath}`
}

export const parseResponse = <T>(
  value: unknown,
  guard: (value: unknown) => value is T,
  label: string,
): T => {
  if (!guard(value)) throw new Error(`The server returned an invalid ${label}.`)
  return value
}

export const api = ky.create({
  prefix: API_BASE_URL,
  credentials: 'same-origin',
  retry: 0,
  hooks: {
    beforeRequest: [
      ({ request }) => {
        if (request.method !== 'GET' && request.method !== 'HEAD') {
          request.headers.set('X-AK-Admin', '1')
        }
      },
    ],
  },
})

export function apiErrorMessage(error: unknown): string {
  if (error instanceof HTTPError) {
    const data = error.data
    if (data && typeof data === 'object' && 'error' in data && typeof data.error === 'string') {
      if (data.error.trim()) return data.error
    }
    return error.message || `Request failed with ${error.response.status}`
  }
  if (error instanceof Error) return error.message
  return String(error)
}
