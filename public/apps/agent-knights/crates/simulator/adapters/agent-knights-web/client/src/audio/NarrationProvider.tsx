import type { ReactNode } from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import { apiUrl } from '../api/client'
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
  gameId: string
  ttsEnabled: boolean
  messages: GameMessage[]
  children: ReactNode
}

/**
 * Per-game narration host. Mount keyed by game id so a game switch resets the
 * watermark, queue and settings-driven state through a normal unmount.
 *
 * Playback is strictly single-channel: one clip (server audio or browser
 * utterance) at a time, FIFO from the queue, so seats never talk over each
 * other even when a whole round of messages lands at once.
 */
export const NarrationProvider = ({
  gameId,
  ttsEnabled,
  messages,
  children,
}: NarrationProviderProps) => {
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
  const serverTts = ttsEnabled && gameId.length > 0
  const supported = serverTts || (speechApiAvailable && (voices.length > 0 || !voicesSettled))

  const voicesRef = useRef(voices)
  const queueRef = useRef<NarrationQueue>(new NarrationQueue())
  const audioRef = useRef<HTMLAudioElement | null>(null)
  const generationRef = useRef(0)
  const speakingRef = useRef(false)
  const gestureUnlockedRef = useRef(pageGestureSeen)
  const watermarkRef = useRef<number | null>(null)
  const rateRef = useRef(rate)
  const volumeRef = useRef(volume)
  const enabledRef = useRef(enabled)
  const autoplayRef = useRef(autoplay)
  const supportedRef = useRef(supported)
  const serverTtsRef = useRef(serverTts)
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

  useEffect(() => {
    serverTtsRef.current = serverTts
  }, [serverTts])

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
    const audio = audioRef.current
    if (audio) {
      audio.onended = null
      audio.onerror = null
      audio.pause()
      audioRef.current = null
    }
    if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
      window.speechSynthesis.cancel()
    }
  }, [])

  // Leaving the game (unmount) always silences speech.
  useEffect(() => stop, [stop])

  const speakWithBrowserVoice = useCallback(
    (item: NarrationItem, generation: number, finish: () => void) => {
      if (typeof window === 'undefined' || !('speechSynthesis' in window)) {
        finish()
        return
      }
      const profile = item.profile
      if (!profile) {
        finish()
        return
      }
      const synth = window.speechSynthesis
      const utterance = new SpeechSynthesisUtterance(item.text)
      const voice = synth.getVoices().find(candidate => candidate.voiceURI === profile.voiceURI)
      if (voice) utterance.voice = voice
      utterance.lang = profile.lang
      utterance.pitch = profile.pitch
      utterance.rate = clamp(profile.rate * rateRef.current, MIN_RATE, MAX_RATE)
      utterance.volume = clamp(volumeRef.current, 0, 1)
      utterance.onend = () => {
        if (generation === generationRef.current) finish()
      }
      utterance.onerror = () => {
        if (generation === generationRef.current) finish()
      }
      speakingRef.current = true
      setSpeakingMessageId(item.messageId)
      // Some browsers leave the queue paused after a cancel or a background pause.
      synth.resume()
      synth.speak(utterance)
    },
    [],
  )

  const speakNext = useCallback(() => {
    if (speakingRef.current) return
    const item = queueRef.current.next()
    if (!item) {
      setSpeakingMessageId(null)
      return
    }
    const generation = generationRef.current
    const finish = () => {
      if (generation !== generationRef.current) return
      speakingRef.current = false
      setSpeakingMessageId(null)
      speakNextRef.current()
    }
    if (item.clipUrl) {
      if (typeof Audio === 'undefined') {
        speakWithBrowserVoice(item, generation, finish)
        return
      }
      const audio = new Audio(item.clipUrl)
      audio.playbackRate = clamp(rateRef.current, MIN_RATE, MAX_RATE)
      audio.volume = clamp(volumeRef.current, 0, 1)
      audioRef.current = audio
      const fallback = () => {
        if (generation !== generationRef.current) return
        audioRef.current = null
        // Server clip failed (provider down, offline): fall back to the browser voice if we can.
        if (item.profile && speechApiAvailable) speakWithBrowserVoice(item, generation, finish)
        else finish()
      }
      audio.onended = () => {
        if (generation !== generationRef.current) return
        audioRef.current = null
        finish()
      }
      audio.onerror = fallback
      speakingRef.current = true
      setSpeakingMessageId(item.messageId)
      void audio.play().catch(fallback)
      return
    }
    speakWithBrowserVoice(item, generation, finish)
  }, [speakWithBrowserVoice, speechApiAvailable])

  useEffect(() => {
    speakNextRef.current = speakNext
  }, [speakNext])

  const narrationItemFor = useCallback(
    (message: GameMessage): NarrationItem | null => {
      const text = normalizeSpeechText(message.text)
      if (!text) return null
      const profile = voiceProfileForSeat(message.seat, voicesRef.current)
      const base = {
        messageId: message.message_id,
        seat: message.seat,
        playerName: message.player_name,
        text,
        profile,
      }
      if (serverTtsRef.current) {
        return { ...base, clipUrl: apiUrl(`games/${gameId}/messages/${message.message_id}/audio`) }
      }
      if (!profile) return null
      return { ...base, clipUrl: null }
    },
    [gameId],
  )

  const play = useCallback(
    (message: GameMessage) => {
      const item = narrationItemFor(message)
      if (!item) return
      gestureUnlockedRef.current = true
      stop()
      queueRef.current.enqueue(item)
      // Chrome can drop a play/speak issued in the same tick as a cancel.
      window.setTimeout(() => speakNextRef.current(), 0)
    },
    [narrationItemFor, stop],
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
