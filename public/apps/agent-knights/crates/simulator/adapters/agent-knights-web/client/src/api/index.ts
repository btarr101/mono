import ky from 'ky'

const API_BASE_URL = import.meta.env.VITE_API_BASE_URL ?? '/api'

export const api = ky.create({
  prefix: API_BASE_URL,
})
