import { useCallback, useEffect, useRef, useState } from 'react'

import { apiErrorMessage } from '../api/client'
import { fetchGameHistory } from '../api/games'
import type { HistoryEvent } from '../api/types'

const PAGE_SIZE = 200
const POLL_INTERVAL_MS = 1500

interface HistoryState {
  events: HistoryEvent[]
  total: number
  loading: boolean
  loadingOlder: boolean
  hasOlder: boolean
  error: string | null
}

const mergeEvents = (existing: HistoryEvent[], incoming: HistoryEvent[]) => {
  if (incoming.length === 0) return existing
  const bySeq = new Map<number, HistoryEvent>()
  for (const event of existing) bySeq.set(event.seq, event)
  for (const event of incoming) bySeq.set(event.seq, event)
  return Array.from(bySeq.values()).sort((left, right) => left.seq - right.seq)
}

export const useGameHistory = (gameId: string, enabled: boolean) => {
  const [state, setState] = useState<HistoryState>({
    events: [],
    total: 0,
    loading: false,
    loadingOlder: false,
    hasOlder: false,
    error: null,
  })
  const [reloadToken, setReloadToken] = useState(0)
  const reload = useCallback(() => setReloadToken(value => value + 1), [])

  const eventsRef = useRef<HistoryEvent[]>([])
  const knownTotalRef = useRef(0)
  const loadedOffsetRef = useRef(0)
  const loadingOlderRef = useRef(false)
  const requestGenerationRef = useRef(0)

  useEffect(() => {
    requestGenerationRef.current += 1
    loadingOlderRef.current = false
    if (!enabled) return
    let cancelled = false
    let timer: number | null = null
    let inFlight = false

    eventsRef.current = []
    knownTotalRef.current = 0
    loadedOffsetRef.current = 0

    const apply = (next: Partial<HistoryState>) => {
      if (cancelled) return
      setState(previous => ({
        ...previous,
        events: eventsRef.current,
        total: knownTotalRef.current,
        hasOlder: loadedOffsetRef.current > 0,
        ...next,
      }))
    }

    const loadLatestWindow = async () => {
      setState(previous => ({ ...previous, loading: true }))
      try {
        const first = await fetchGameHistory(gameId, 0, PAGE_SIZE)
        let page = first
        if (first.total > PAGE_SIZE) {
          page = await fetchGameHistory(gameId, Math.max(0, first.total - PAGE_SIZE), PAGE_SIZE)
        }
        if (cancelled) return
        eventsRef.current = page.events
        knownTotalRef.current = page.total
        loadedOffsetRef.current = Math.max(0, page.total - page.events.length)
        apply({ loading: false, error: null })
      } catch (error) {
        apply({ loading: false, error: await apiErrorMessage(error) })
      }
    }

    const poll = async () => {
      if (cancelled || inFlight) return
      if (typeof document !== 'undefined' && document.visibilityState === 'hidden') return
      inFlight = true
      try {
        let offset = knownTotalRef.current
        for (let guard = 0; guard < 20; guard += 1) {
          const page = await fetchGameHistory(gameId, offset, PAGE_SIZE)
          if (cancelled) return
          if (page.total < knownTotalRef.current) {
            await loadLatestWindow()
            return
          }
          if (page.events.length === 0) {
            if (page.total !== offset) {
              await loadLatestWindow()
            }
            break
          }
          eventsRef.current = mergeEvents(eventsRef.current, page.events)
          offset += page.events.length
          knownTotalRef.current = offset
          apply({ error: null })
          if (page.events.length < PAGE_SIZE) break
        }
      } catch (error) {
        apply({ error: await apiErrorMessage(error) })
      } finally {
        inFlight = false
      }
    }

    void loadLatestWindow()
    timer = window.setInterval(() => {
      void poll()
    }, POLL_INTERVAL_MS)

    return () => {
      cancelled = true
      if (timer !== null) window.clearInterval(timer)
    }
  }, [gameId, enabled, reloadToken])

  const loadOlder = useCallback(async () => {
    if (!enabled || loadingOlderRef.current || loadedOffsetRef.current <= 0) return
    const generation = requestGenerationRef.current
    const offset = Math.max(0, loadedOffsetRef.current - PAGE_SIZE)
    loadingOlderRef.current = true
    setState(previous => ({ ...previous, loadingOlder: true }))
    try {
      const page = await fetchGameHistory(gameId, offset, PAGE_SIZE)
      if (requestGenerationRef.current !== generation) return
      eventsRef.current = mergeEvents(page.events, eventsRef.current)
      knownTotalRef.current = Math.max(knownTotalRef.current, page.total)
      loadedOffsetRef.current = offset
      setState(previous => ({
        ...previous,
        events: eventsRef.current,
        total: knownTotalRef.current,
        hasOlder: loadedOffsetRef.current > 0,
        loadingOlder: false,
        error: null,
      }))
    } catch (error) {
      if (requestGenerationRef.current !== generation) return
      const message = await apiErrorMessage(error)
      if (requestGenerationRef.current !== generation) return
      setState(previous => ({
        ...previous,
        loadingOlder: false,
        error: message,
      }))
    } finally {
      if (requestGenerationRef.current === generation) loadingOlderRef.current = false
    }
  }, [gameId, enabled])

  return { ...state, reload, loadOlder }
}
