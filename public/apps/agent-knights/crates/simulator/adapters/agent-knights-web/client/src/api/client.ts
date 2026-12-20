import { HTTPError } from 'ky'
import ky from 'ky'

export const API_BASE_URL = import.meta.env.VITE_API_BASE_URL ?? '/api'

export const apiUrl = (path: string) =>
  `${API_BASE_URL.replace(/\/$/, '')}/${path.replace(/^\//, '')}`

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

export async function apiErrorMessage(error: unknown): Promise<string> {
  if (error instanceof HTTPError) {
    try {
      const body = (await error.response.clone().json()) as { error?: string }
      if (body.error) return body.error
    } catch {
      // fall through to status text
    }
    return error.message || `Request failed with ${error.response.status}`
  }
  if (error instanceof Error) return error.message
  return String(error)
}
