import { useEffect, useState } from 'react'

const parseTimestampMs = (value: string | null | undefined) => {
  if (!value) return Number.NaN
  const time = new Date(value).getTime()
  return Number.isFinite(time) ? time : Number.NaN
}

export const useNow = (intervalMs: number, active = true) => {
  const [now, setNow] = useState(() => Date.now())

  useEffect(() => {
    if (!active) return
    const timer = window.setInterval(() => setNow(Date.now()), intervalMs)
    return () => window.clearInterval(timer)
  }, [intervalMs, active])

  return now
}

export interface CountdownState {
  remainingMs: number
  remainingSeconds: number
  percent: number
}

export const useCountdown = (
  expiresAt: string | null | undefined,
  intervalMs = 500,
): CountdownState | null => {
  const expiresAtMs = parseTimestampMs(expiresAt)
  const valid = Number.isFinite(expiresAtMs)
  const [maxMs] = useState(() => (valid ? Math.max(expiresAtMs - Date.now(), 1000) : 1000))
  const now = useNow(intervalMs, valid)

  if (!valid) return null

  const remainingMs = Math.max(0, expiresAtMs - now)
  const percent = Math.min(100, Math.max(0, (remainingMs / maxMs) * 100))
  return {
    remainingMs,
    remainingSeconds: Math.ceil(remainingMs / 1000),
    percent,
  }
}
