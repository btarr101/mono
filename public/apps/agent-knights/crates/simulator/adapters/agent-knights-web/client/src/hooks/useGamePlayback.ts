import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import { apiErrorMessage } from '../api/client'
import { fetchGamePlayback, fetchPlaybackFrame } from '../api/games'
import type { GameMessage } from '../api/types'
import { resolveGameState } from '../game/game-state'

export const parsePlaybackTimestamp = (iso: string) => {
  const time = Date.parse(iso.replace(/(\.\d{3})\d+/, '$1'))
  return Number.isFinite(time) ? time : 0
}

export interface PlaybackTimeline {
  start: number
  frameTimes: number[]
  duration: number
  markers: { id: number; seat: number; at: number }[]
  ticks: { index: number; at: number }[]
}

export const useGamePlayback = (
  gameId: string | undefined,
  enabled: boolean,
  isLive = false,
) => {
  const [playing, setPlaying] = useState(false)
  const [speed, setSpeed] = useState<number>(4)
  const [positionMs, setPositionMs] = useState(0)
  const [followingLive, setFollowingLive] = useState(isLive)

  const query = useQuery({
    queryKey: ['game', gameId, 'playback'],
    queryFn: () => fetchGamePlayback(gameId ?? ''),
    enabled: Boolean(gameId) && enabled,
    retry: false,
    refetchInterval: result =>
      result.state.data?.state === 'building' ? 750 : isLive ? 2000 : false,
  })

  const playback = query.data
  const track = playback?.track ?? null

  const timeline = useMemo<PlaybackTimeline | null>(() => {
    const firstFrame = track?.frames[0]
    if (!track || !firstFrame) return null
    const start = parsePlaybackTimestamp(firstFrame.at)
    const frameTimes = track.frames.map(frame =>
      Math.max(0, parsePlaybackTimestamp(frame.at) - start),
    )
    const lastFrame = frameTimes[frameTimes.length - 1] ?? 0
    const duration = Math.max(track.duration_ms, lastFrame, 1)
    const markers = track.messages
      .map(message => ({
        id: message.message_id,
        seat: message.seat,
        at: Math.min(duration, Math.max(0, parsePlaybackTimestamp(message.created_at) - start)),
      }))
      .filter(marker => marker.at >= 0 && marker.at <= duration)
    const ticks = track.frames
      .filter(
        (_, index) =>
          track.frames.length <= 160 ||
          index % Math.ceil(track.frames.length / 160) === 0,
      )
      .map(frame => ({
        index: frame.index,
        at: Math.min(duration, Math.max(0, parsePlaybackTimestamp(frame.at) - start)),
      }))
    return { start, frameTimes, duration, markers, ticks }
  }, [track])

  const activeFrameIndex = useMemo(() => {
    if (!timeline) return 0
    let index = 0
    for (let candidate = 0; candidate < timeline.frameTimes.length; candidate += 1) {
      const candidateTime = timeline.frameTimes[candidate] ?? 0
      if (candidateTime <= positionMs) index = candidate
      else break
    }
    return index
  }, [timeline, positionMs])

  const activeFrame = track?.frames[activeFrameIndex] ?? null

  const frameQuery = useQuery({
    queryKey: ['game', gameId, 'playback-frame', activeFrameIndex],
    queryFn: () => fetchPlaybackFrame(gameId ?? '', activeFrameIndex),
    enabled: Boolean(gameId) && enabled && track !== null && activeFrame !== null,
    staleTime: Infinity,
    placeholderData: keepPreviousData,
  })

  const resolved = useMemo(() => resolveGameState(frameQuery.data), [frameQuery.data])

  const visibleMessages = useMemo<GameMessage[]>(() => {
    if (!track || !timeline) return []
    const cutoff = timeline.start + positionMs
    return track.messages.filter(
      message => parsePlaybackTimestamp(message.created_at) <= cutoff,
    )
  }, [track, timeline, positionMs])

  useEffect(() => {
    setPositionMs(0)
    setPlaying(false)
    setFollowingLive(isLive)
  }, [gameId]) // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setFollowingLive(isLive)
  }, [gameId, isLive])

  const wasLiveRef = useRef(isLive)
  useEffect(() => {
    if (wasLiveRef.current && !isLive) void query.refetch()
    wasLiveRef.current = isLive
  }, [isLive]) // eslint-disable-line react-hooks/exhaustive-deps

  const duration = timeline?.duration ?? 0
  useEffect(() => {
    if (isLive && followingLive && timeline) {
      setPositionMs(timeline.duration)
    }
  }, [isLive, followingLive, duration]) // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!playing || !timeline) return
    let animationFrame = 0
    let last = performance.now()
    const step = (now: number) => {
      const delta = now - last
      last = now
      setPositionMs(previous => {
        const next = previous + delta * speed
        if (next >= timeline.duration) {
          if (isLive) {
            setPlaying(false)
            setFollowingLive(true)
          } else {
            setPlaying(false)
          }
          return timeline.duration
        }
        return next
      })
      animationFrame = requestAnimationFrame(step)
    }
    animationFrame = requestAnimationFrame(step)
    return () => cancelAnimationFrame(animationFrame)
  }, [playing, speed, timeline, isLive])

  const seekTo = useCallback(
    (value: number) => {
      if (!timeline) return
      setPositionMs(Math.min(timeline.duration, Math.max(0, value)))
    },
    [timeline],
  )

  const handleScrub = useCallback(
    (value: number) => {
      if (!timeline) return
      setPlaying(false)
      const clamped = Math.min(timeline.duration, Math.max(0, value))
      setPositionMs(clamped)
      if (isLive) {
        setFollowingLive(clamped >= timeline.duration - 1)
      }
    },
    [timeline, isLive],
  )

  const goLive = useCallback(() => {
    setPlaying(false)
    setFollowingLive(true)
    if (timeline) setPositionMs(timeline.duration)
  }, [timeline])

  const togglePlay = useCallback(() => {
    if (!timeline) return
    if (isLive && followingLive) {
      // Pausing a live stream freezes at the live edge so the user can scrub
      // back or keep watching from this point as a time-shifted recording.
      setFollowingLive(false)
      setPlaying(false)
      return
    }
    if (isLive && positionMs >= timeline.duration - 1) {
      setFollowingLive(true)
      setPlaying(false)
      return
    }
    if (playing) {
      setPlaying(false)
      return
    }
    if (!isLive && positionMs >= timeline.duration - 1) {
      setPositionMs(0)
    }
    setPlaying(true)
  }, [timeline, isLive, followingLive, positionMs, playing])

  const jumpFrame = useCallback(
    (direction: -1 | 1) => {
      if (!timeline) return
      setPlaying(false)
      if (isLive) setFollowingLive(false)
      let target = activeFrameIndex + direction
      if (direction < 0 && positionMs > (timeline.frameTimes[activeFrameIndex] ?? 0) + 1) {
        target = activeFrameIndex
      }
      target = Math.min(timeline.frameTimes.length - 1, Math.max(0, target))
      setPositionMs(timeline.frameTimes[target] ?? 0)
    },
    [activeFrameIndex, positionMs, timeline, isLive],
  )

  const building = Boolean(enabled) && (query.isPending || playback?.state === 'building')
  const errorMessage = query.error
    ? apiErrorMessage(query.error)
    : playback?.state === 'failed'
      ? (playback.message ?? 'The playback track could not be built.')
      : frameQuery.error
        ? apiErrorMessage(frameQuery.error)
        : null

  return {
    status: playback,
    track,
    timeline,
    building,
    errorMessage,
    ready: track !== null && timeline !== null,
    frameState: resolved,
    frameLoading: Boolean(enabled && track !== null && resolved === null),
    activeFrame,
    activeFrameIndex,
    frameCount: track?.frames.length ?? 0,
    playing,
    speed,
    positionMs,
    duration,
    absoluteTimeMs: timeline ? timeline.start + positionMs : null,
    visibleMessages,
    followingLive,
    isLive,
    goLive,
    togglePlay,
    setPlaying,
    setSpeed,
    seekTo,
    handleScrub,
    jumpFrame,
  }
}

export type GamePlayback = ReturnType<typeof useGamePlayback>
