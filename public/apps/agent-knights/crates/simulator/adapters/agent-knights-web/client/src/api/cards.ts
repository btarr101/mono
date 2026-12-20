import { api } from './client'
import type { CardDetails, CardFace } from './types'

export const cardLookupName = (name: string) => {
  const [front] = name.split(' // ')
  return (front ?? name).trim()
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

interface ScryfallSearchResponse {
  data?: ScryfallCard[]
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
  const data = (await response.json()) as ScryfallSearchResponse
  const card = data.data?.find(
    candidate => candidate.name?.toLowerCase() === tokenName.toLowerCase(),
  )
  if (!card) throw new Error(`Scryfall token not found for ${name}`)
  return toCardDetails(card, name)
}

export const fetchCardDetails = async (name: string) => {
  try {
    return await api.get(`cards/${encodeURIComponent(cardLookupName(name))}`).json<CardDetails>()
  } catch (error) {
    if (!/\btoken\b/i.test(name)) throw error
    return fetchTokenDetails(name)
  }
}
