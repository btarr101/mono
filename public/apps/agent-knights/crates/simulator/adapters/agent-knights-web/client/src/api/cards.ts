import { api } from './client'
import type { CardDetails } from './types'

export const cardLookupName = (name: string) => {
  const [front] = name.split(' // ')
  return (front ?? name).trim()
}

export const fetchCardDetails = (name: string) =>
  api.get(`cards/${encodeURIComponent(cardLookupName(name))}`).json<CardDetails>()
