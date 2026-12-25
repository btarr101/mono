export interface SeatVoiceProfile {
  /** null lets the browser pick its default voice (only used if the list empties mid-game). */
  voiceURI: string | null
  lang: string
  pitch: number
  rate: number
}

export type MessageAuthor = {
  seat: number
  kind?: 'seat' | 'admin'
}

/** Pitch ladder keeps seats distinguishable even when they share a voice. */
export const PITCH_LADDER = [0.85, 1.0, 1.15, 1.3] as const
/** Admin posts (when author kind exists) use a slot after the four seats. */
export const ADMIN_SLOT = 4

export const authorSlot = (author: MessageAuthor) => {
  if (author.kind === 'admin') return ADMIN_SLOT
  const seat = Math.trunc(author.seat)
  return seat >= 0 ? seat : 0
}

/** English voices first when any exist, then deterministic sort: local, lang, name, URI. */
export const availableVoices = (): SpeechSynthesisVoice[] => {
  if (typeof window === 'undefined' || !('speechSynthesis' in window)) return []
  const all = window.speechSynthesis.getVoices()
  if (all.length === 0) return []
  const english = all.filter(voice => voice.lang.toLowerCase().startsWith('en'))
  const pool = english.length > 0 ? english : all
  return pool.slice().sort((left, right) => {
    if (left.localService !== right.localService) return left.localService ? -1 : 1
    return (
      left.lang.localeCompare(right.lang) ||
      left.name.localeCompare(right.name) ||
      left.voiceURI.localeCompare(right.voiceURI)
    )
  })
}

export const voiceProfileForAuthor = (
  author: MessageAuthor,
  voices: SpeechSynthesisVoice[],
): SeatVoiceProfile | null => {
  if (voices.length === 0) return null
  const slot = authorSlot(author)
  const voice = voices[slot % voices.length]
  if (!voice) return null
  return {
    voiceURI: voice.voiceURI,
    lang: voice.lang,
    pitch: PITCH_LADDER[slot % PITCH_LADDER.length] ?? 1,
    rate: 1,
  }
}
