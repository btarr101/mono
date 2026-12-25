import type { ReactNode } from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import type { GameMessage } from '../api/types'
import { type NarrationApi, NarrationContext } from './narration-context'
import { advanceWatermark, type NarrationItem, NarrationQueue, normalizeSpeechText } from './queue'
import { availableVoices, voiceProfileForSeat } from './voices'

const STORAGE_KEYS = {
  enabled: 'ak.voice.enabled',
  autoplay: 'ak.voice.autoplay',
  rate: 'ak.voice.rate',
  volume: 'ak.voice.volume',
} as const

// Track any page gesture from module load so a game opened by a click (or a
// page that already has sticky activation) satisfies the autoplay gate even
// when the provider mounts after that click.
let pageGestureSeen = false

const markPageGesture = () => {
  pageGestureSeen = true
  window.removeEventListener('pointerdown', markPageGesture)
  window.removeEventListener('keydown', markPageGesture)
}

if (typeof window !== 'undefined') {
  window.addEventListener('pointerdown', markPageGesture, { passive: true })
  window.addEventListener('keydown', markPageGesture)
}

const hasUserGesture = (unlocked: boolean) => {
  if (unlocked || pageGestureSeen) return true
  if (typeof navigator === 'undefined') return false
  const userActivation = (navigator as unknown as { userActivation?: { hasBeenActive?: boolean } })
    .userActivation
  return userActivation?.hasBeenActive === true
}

const DEFAULT_RATE = 1
const MIN_RATE = 0.5
const MAX_RATE = 2
const DEFAULT_VOLUME = 1
const VOICE_LOAD_TIMEOUT_MS = 2000

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))

const readFlag = (key: string, fallback: boolean) => {
  try {
    const raw = window.localStorage.getItem(key)
    if (raw === null) return fallback
    const parsed: unknown = JSON.parse(raw)
    return typeof parsed === 'boolean' ? parsed : fallback
  } catch {
    return fallback
  }
}

const readNumber = (key: string, fallback: number, min: number, max: number) => {
  try {
    const raw = window.localStorage.getItem(key)
    if (raw === null) return fallback
    const parsed: unknown = JSON.parse(raw)
    return typeof parsed === 'number' && Number.isFinite(parsed)
      ? clamp(parsed, min, max)
      : fallback
  } catch {
    return fallback
  }
}

const writeSetting = (key: string, value: boolean | number) => {
  try {
    window.localStorage.setItem(key, JSON.stringify(value))
  } catch {
    // Private mode or full storage: settings just stay in memory.
  }
}

interface NarrationProviderProps {
  messages: GameMessage[]
  children: ReactNode
}

/**
 * Per-game narration host. Mount keyed by game id so a game switch resets the
 * watermark, queue and settings-driven state through a normal unmount.
 */
export const NarrationProvider = ({ messages, children }: NarrationProviderProps) => {
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>([])
  const [enabled, setEnabledState] = useState(() => readFlag(STORAGE_KEYS.enabled, false))
  const [autoplay, setAutoplayState] = useState(() => readFlag(STORAGE_KEYS.autoplay, true))
  const [rate, setRateState] = useState(() =>
    readNumber(STORAGE_KEYS.rate, DEFAULT_RATE, MIN_RATE, MAX_RATE),
  )
  const [volume, setVolumeState] = useState(() =>
    readNumber(STORAGE_KEYS.volume, DEFAULT_VOLUME, 0, 1),
  )
  const [speakingMessageId, setSpeakingMessageId] = useState<number | null>(null)
  const [voicesSettled, setVoicesSettled] = useState(false)

  const speechApiAvailable =
    typeof window !== 'undefined' &&
    'speechSynthesis' in window &&
    typeof SpeechSynthesisUtterance !== 'undefined'
  const supported = speechApiAvailable && (voices.length > 0 || !voicesSettled)

  const voicesRef = useRef(voices)
  const queueRef = useRef<NarrationQueue>(new NarrationQueue())
  const generationRef = useRef(0)
  const speakingRef = useRef(false)
  const gestureUnlockedRef = useRef(pageGestureSeen)
  const watermarkRef = useRef<number | null>(null)
  const rateRef = useRef(rate)
  const volumeRef = useRef(volume)
  const enabledRef = useRef(enabled)
  const autoplayRef = useRef(autoplay)
  const supportedRef = useRef(supported)
  const speakNextRef = useRef<() => void>(() => {})

  useEffect(() => {
    voicesRef.current = voices
  }, [voices])

  useEffect(() => {
    rateRef.current = rate
  }, [rate])

  useEffect(() => {
    volumeRef.current = volume
  }, [volume])

  useEffect(() => {
    enabledRef.current = enabled
  }, [enabled])

  useEffect(() => {
    autoplayRef.current = autoplay
  }, [autoplay])

  useEffect(() => {
    supportedRef.current = supported
  }, [supported])

  // Chrome populates the voice list asynchronously; wait for voiceschanged or time out.
  useEffect(() => {
    if (!speechApiAvailable) return
    let cancelled = false
    const load = () => {
      if (cancelled) return
      setVoices(availableVoices())
    }
    load()
    window.speechSynthesis.addEventListener('voiceschanged', load)
    const timer = window.setTimeout(() => {
      load()
      if (!cancelled) setVoicesSettled(true)
    }, VOICE_LOAD_TIMEOUT_MS)
    return () => {
      cancelled = true
      window.speechSynthesis.removeEventListener('voiceschanged', load)
      window.clearTimeout(timer)
    }
  }, [speechApiAvailable])

  // Autoplay is only allowed after the first user gesture.
  useEffect(() => {
    const unlock = () => {
      gestureUnlockedRef.current = true
      window.removeEventListener('pointerdown', unlock)
      window.removeEventListener('keydown', unlock)
    }
    window.addEventListener('pointerdown', unlock, { passive: true })
    window.addEventListener('keydown', unlock)
    return () => {
      window.removeEventListener('pointerdown', unlock)
      window.removeEventListener('keydown', unlock)
    }
  }, [])

  const stop = useCallback(() => {
    generationRef.current += 1
    queueRef.current.clear()
    speakingRef.current = false
    setSpeakingMessageId(null)
    if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
      window.speechSynthesis.cancel()
    }
  }, [])

  // Leaving the game (unmount) always silences speech.
  useEffect(() => stop, [stop])

  const speakNext = useCallback(() => {
    if (speakingRef.current) return
    if (typeof window === 'undefined' || !('speechSynthesis' in window)) return
    const synth = window.speechSynthesis
    const item = queueRef.current.next()
    if (!item) {
      setSpeakingMessageId(null)
      return
    }
    const generation = generationRef.current
    const utterance = new SpeechSynthesisUtterance(item.text)
    const voice = synth.getVoices().find(candidate => candidate.voiceURI === item.profile.voiceURI)
    if (voice) utterance.voice = voice
    utterance.lang = item.profile.lang
    utterance.pitch = item.profile.pitch
    utterance.rate = clamp(item.profile.rate * rateRef.current, MIN_RATE, MAX_RATE)
    utterance.volume = clamp(volumeRef.current, 0, 1)
    const finish = () => {
      if (generation !== generationRef.current) return
      speakingRef.current = false
      setSpeakingMessageId(null)
      speakNextRef.current()
    }
    utterance.onend = finish
    utterance.onerror = finish
    speakingRef.current = true
    setSpeakingMessageId(item.messageId)
    // Some browsers leave the queue paused after a cancel or a background pause.
    synth.resume()
    synth.speak(utterance)
  }, [])

  useEffect(() => {
    speakNextRef.current = speakNext
  }, [speakNext])

  const narrationItemFor = useCallback((message: GameMessage): NarrationItem | null => {
    const profile = voiceProfileForSeat(message.seat, voicesRef.current)
    if (!profile) return null
    const text = normalizeSpeechText(message.text)
    if (!text) return null
    return {
      messageId: message.message_id,
      seat: message.seat,
      playerName: message.player_name,
      text,
      profile,
    }
  }, [])

  const play = useCallback(
    (message: GameMessage) => {
      if (typeof window === 'undefined' || !('speechSynthesis' in window)) return
      const item = narrationItemFor(message)
      if (!item) return
      gestureUnlockedRef.current = true
      generationRef.current += 1
      window.speechSynthesis.cancel()
      queueRef.current.clear()
      speakingRef.current = false
      setSpeakingMessageId(null)
      queueRef.current.enqueue(item)
      // Chrome can drop a speak() issued in the same tick as cancel().
      window.setTimeout(() => speakNextRef.current(), 0)
    },
    [narrationItemFor],
  )

  // New messages only: the first snapshot sets the watermark (even when it is
  // empty) so history and seeded greetings are never spoken on load, while the
  // first message posted afterwards still is. The watermark advances even when
  // narration is off or muted.
  useEffect(() => {
    const previous = watermarkRef.current
    const { watermark, fresh } = advanceWatermark(messages, previous)
    watermarkRef.current = watermark
    if (previous === null || fresh.length === 0) return
    if (
      !enabledRef.current ||
      !autoplayRef.current ||
      !hasUserGesture(gestureUnlockedRef.current) ||
      !supportedRef.current
    ) {
      return
    }
    let enqueued = false
    for (const message of fresh) {
      const item = narrationItemFor(message)
      if (item && queueRef.current.enqueue(item)) enqueued = true
    }
    if (enqueued) speakNextRef.current()
  }, [messages, narrationItemFor])

  const setEnabled = useCallback(
    (value: boolean) => {
      if (value) gestureUnlockedRef.current = true
      setEnabledState(value)
      writeSetting(STORAGE_KEYS.enabled, value)
      if (!value) stop()
    },
    [stop],
  )

  const setAutoplay = useCallback((value: boolean) => {
    if (value) gestureUnlockedRef.current = true
    setAutoplayState(value)
    writeSetting(STORAGE_KEYS.autoplay, value)
  }, [])

  const setRate = useCallback((value: number) => {
    const next = clamp(value, MIN_RATE, MAX_RATE)
    setRateState(next)
    writeSetting(STORAGE_KEYS.rate, next)
  }, [])

  const setVolume = useCallback((value: number) => {
    const next = clamp(value, 0, 1)
    setVolumeState(next)
    writeSetting(STORAGE_KEYS.volume, next)
  }, [])

  // Mobile browsers can pause the synthesizer when the tab is backgrounded.
  useEffect(() => {
    const onVisibility = () => {
      if (
        document.visibilityState === 'visible' &&
        typeof window !== 'undefined' &&
        'speechSynthesis' in window
      ) {
        window.speechSynthesis.resume()
      }
    }
    document.addEventListener('visibilitychange', onVisibility)
    return () => document.removeEventListener('visibilitychange', onVisibility)
  }, [])

  const api = useMemo<NarrationApi>(
    () => ({
      supported,
      enabled,
      autoplay,
      rate,
      volume,
      speakingMessageId,
      setEnabled,
      setAutoplay,
      setRate,
      setVolume,
      play,
      stop,
    }),
    [
      supported,
      enabled,
      autoplay,
      rate,
      volume,
      speakingMessageId,
      setEnabled,
      setAutoplay,
      setRate,
      setVolume,
      play,
      stop,
    ],
  )

  return <NarrationContext.Provider value={api}>{children}</NarrationContext.Provider>
}
