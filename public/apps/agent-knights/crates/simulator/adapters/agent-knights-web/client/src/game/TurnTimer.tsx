import { useEffect, useState } from 'react'

const formatElapsed = (startedAt: number, now: number) => {
  const totalSeconds = Math.max(0, Math.floor((now - startedAt) / 1000))
  const hours = Math.floor(totalSeconds / 3600)
  const minutes = Math.floor((totalSeconds % 3600) / 60)
  const seconds = totalSeconds % 60
  const clock = `${minutes}:${String(seconds).padStart(2, '0')}`
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`
    : clock
}

interface TurnTimerProps {
  startedAt: number | null
  className?: string
  prefix?: string
}

export const TurnTimer = ({ startedAt, className, prefix = '' }: TurnTimerProps) => {
  const [now, setNow] = useState(() => Date.now())

  useEffect(() => {
    if (startedAt === null) return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [startedAt])

  if (startedAt === null) return null

  const elapsed = formatElapsed(startedAt, now)
  return (
    <span className={className} title="Elapsed time this turn">
      {prefix}
      {elapsed}
    </span>
  )
}
