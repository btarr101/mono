import { HTTPError } from 'ky'

import { api, parseResponse } from './client'
import { isCardDetails } from './guards'
import type { CardDetails, CardFace } from './types'

export const cardLookupName = (name: string) => {
  const [front] = name.split(' // ')
  return (front ?? name).trim()
}

export const cardFaceIndex = (faces: ReadonlyArray<{ name: string }>, name: string) => {
  const exact = name.trim().toLowerCase()
  const exactIndex = faces.findIndex(face => face.name.trim().toLowerCase() === exact)
  if (exactIndex >= 0) return exactIndex
  const front = cardLookupName(name).toLowerCase()
  return faces.findIndex(face => face.name.trim().toLowerCase() === front)
}

export const matchCardFace = <T extends { name: string }>(
  faces: ReadonlyArray<T>,
  name: string,
): T | undefined => {
  const index = cardFaceIndex(faces, name)
  return index >= 0 ? faces[index] : undefined
}

interface ScryfallImageUris {
  small?: string
  normal?: string
}

interface ScryfallFace {
  name?: string
  mana_cost?: string
  type_line?: string
  oracle_text?: string
  image_uris?: ScryfallImageUris
}

interface ScryfallCard {
  name?: string
  oracle_id?: string
  mana_cost?: string
  type_line?: string
  oracle_text?: string
  color_identity?: string[]
  power?: string
  toughness?: string
  image_uris?: ScryfallImageUris
  card_faces?: ScryfallFace[]
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null

const isScryfallCard = (value: unknown): value is ScryfallCard => {
  if (!isRecord(value)) return false
  const optionalString = (key: string) => value[key] === undefined || typeof value[key] === 'string'
  return (
    optionalString('name') &&
    optionalString('oracle_id') &&
    optionalString('mana_cost') &&
    optionalString('type_line') &&
    optionalString('oracle_text') &&
    optionalString('power') &&
    optionalString('toughness') &&
    (value.color_identity === undefined ||
      (Array.isArray(value.color_identity) &&
        value.color_identity.every(color => typeof color === 'string'))) &&
    (value.card_faces === undefined || Array.isArray(value.card_faces))
  )
}

const parseScryfallCards = (value: unknown): ScryfallCard[] => {
  if (!isRecord(value) || !Array.isArray(value.data)) {
    throw new Error('Scryfall returned an unexpected card search response.')
  }
  return value.data.filter(isScryfallCard)
}

const toCardDetails = (card: ScryfallCard, fallbackName: string): CardDetails => {
  const faces: CardFace[] = (card.card_faces ?? []).map(face => ({
    name: face.name ?? card.name ?? fallbackName,
    mana_cost: face.mana_cost ?? null,
    type_line: face.type_line ?? null,
    oracle_text: face.oracle_text ?? null,
    image_uri_small: face.image_uris?.small ?? null,
    image_uri_normal: face.image_uris?.normal ?? null,
  }))
  return {
    name: card.name ?? fallbackName,
    oracle_id: card.oracle_id ?? null,
    mana_cost: card.mana_cost ?? null,
    type_line: card.type_line ?? faces[0]?.type_line ?? 'Token',
    oracle_text: card.oracle_text ?? null,
    color_identity: card.color_identity ?? [],
    power: card.power ?? null,
    toughness: card.toughness ?? null,
    image_uri_small: card.image_uris?.small ?? faces[0]?.image_uri_small ?? null,
    image_uri_normal: card.image_uris?.normal ?? faces[0]?.image_uri_normal ?? null,
    card_faces: faces,
  }
}

const fetchTokenDetails = async (name: string): Promise<CardDetails> => {
  const tokenName = name
    .replace(/\btoken\b/gi, '')
    .replace(/\s+/g, ' ')
    .trim()
  if (!tokenName) throw new Error(`unable to derive token name from ${name}`)

  const query = encodeURIComponent(`is:token name:"${tokenName}"`)
  const response = await fetch(`https://api.scryfall.com/cards/search?q=${query}&unique=cards`)
  if (!response.ok) throw new Error(`Scryfall token lookup failed for ${name}`)
  const cards = parseScryfallCards(await response.json())
  const card = cards.find(candidate => candidate.name?.toLowerCase() === tokenName.toLowerCase())
  if (!card) throw new Error(`Scryfall token not found for ${name}`)
  return toCardDetails(card, name)
}

export const fetchCardDetails = async (name: string) => {
  try {
    const value = await api.get(`cards/${encodeURIComponent(cardLookupName(name))}`).json<unknown>()
    return parseResponse(value, isCardDetails, 'card details')
  } catch (error) {
    const notFound = error instanceof HTTPError && error.response.status === 404
    if (!notFound || !/\btoken\b/i.test(name)) throw error
    return fetchTokenDetails(name)
  }
}
