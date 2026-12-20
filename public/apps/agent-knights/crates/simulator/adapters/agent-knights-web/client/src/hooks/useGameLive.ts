import { useCallback, useEffect, useRef, useState } from 'react'

import { apiErrorMessage, apiUrl } from '../api/client'
import { fetchGameMessages, fetchGameMetadata, fetchGameState } from '../api/games'
import type { GameEventUpdate } from '../api/types'

export type LiveConnection = 'connecting' | 'live' | 'reconnecting'

interface LiveState {
  snapshot: GameEventUpdate | null
  connection: LiveConnection
  error: string | null
}

const POLL_INTERVAL_MS = 1500

export const useGameLive = (gameId: string, enabled: boolean) => {
  const [state, setState] = useState<LiveState>({
    snapshot: null,
    connection: 'connecting',
    error: null,
  })
  const [reloadToken, setReloadToken] = useState(0)
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const reconnect = useCallback(() => setReloadToken(value => value + 1), [])

  useEffect(() => {
    if (!enabled) return
    let cancelled = false
    let eventSource: EventSource | null = null
    let pollTimer: number | null = null
    let polling = false
    let pollInFlight = false

    const refresh = async () => {
      if (cancelled || pollInFlight) return
      pollInFlight = true
      try {
        const [metadata, gameState, messages] = await Promise.all([
          fetchGameMetadata(gameId),
          fetchGameState(gameId),
          fetchGameMessages(gameId),
        ])
        if (cancelled) return
        const snapshot: GameEventUpdate = { metadata, state: gameState, messages }
        setState(previous => ({
          snapshot,
          connection:
            eventSource?.readyState === EventSource.OPEN
              ? 'live'
              : previous.snapshot
                ? 'reconnecting'
                : 'connecting',
          error: null,
        }))
      } catch (error) {
        const message = await apiErrorMessage(error)
        if (!cancelled) {
          setState(previous => ({
            ...previous,
            connection: previous.snapshot ? 'reconnecting' : 'connecting',
            error: message,
          }))
        }
      } finally {
        pollInFlight = false
      }
    }

    const stopPolling = () => {
      polling = false
      if (pollTimer !== null) {
        window.clearInterval(pollTimer)
        pollTimer = null
      }
    }

    const startPolling = () => {
      if (polling) return
      polling = true
      pollTimer = window.setInterval(() => {
        void refresh()
      }, POLL_INTERVAL_MS)
    }

    setState(previous => ({
      ...previous,
      connection: previous.snapshot ? 'reconnecting' : 'connecting',
    }))

    void refresh()
    startPolling()

    try {
      eventSource = new EventSource(apiUrl(`games/${gameId}/events`))
      eventSource.addEventListener('update', event => {
        if (cancelled) return
        try {
          const parsed = JSON.parse((event as MessageEvent).data) as GameEventUpdate
          setState({ snapshot: parsed, connection: 'live', error: null })
          stopPolling()
        } catch {
          // ignore malformed frames; polling stays available
        }
      })
      eventSource.onopen = () => {
        if (cancelled) return
        setState(previous => ({
          ...previous,
          connection: 'live',
          error: null,
        }))
        stopPolling()
      }
      eventSource.onerror = () => {
        if (cancelled) return
        setState(previous => ({ ...previous, connection: 'reconnecting' }))
        startPolling()
      }
    } catch (error) {
      setState(previous => ({
        ...previous,
        connection: 'reconnecting',
        error: error instanceof Error ? error.message : String(error),
      }))
      startPolling()
    }

    return () => {
      cancelled = true
      stopPolling()
      eventSource?.close()
    }
  }, [gameId, enabled, reloadToken])

  return {
    ...state,
    reconnect,
  }
}
