import { ActionIcon, Button, Group, Progress, Text } from '@mantine/core'

import type { PlaybackPhase } from '../api/types'
import type { GamePlayback } from '../hooks/useGamePlayback'
import { roundTurnLabel } from './game-format'

const SPEEDS = [1, 4, 16, 64] as const

interface PlaybackBarProps {
  playback: GamePlayback
  active: boolean
  canReturnLive: boolean
  onToggleMode: () => void
}

const formatPlaybackTime = (milliseconds: number) => {
  const totalSeconds = Math.max(0, Math.floor(milliseconds / 1000))
  const hours = Math.floor(totalSeconds / 3600)
  const minutes = Math.floor((totalSeconds % 3600) / 60)
  const seconds = totalSeconds % 60
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`
  }
  return `${minutes}:${String(seconds).padStart(2, '0')}`
}

const phaseProgressLabel = (phase: PlaybackPhase) => {
  switch (phase) {
    case 'loading_action_log':
      return 'Loading action log'
    case 'preparing_setup':
      return 'Preparing decks'
    case 'replaying':
      return 'Rebuilding table states'
    case 'ready':
      return 'Ready'
    case 'failed':
      return 'Failed'
  }
}

export const PlaybackBar = ({
  playback,
  active,
  canReturnLive,
  onToggleMode,
}: PlaybackBarProps) => {
  if (!active) {
    return (
      <div className="playback-bar playback-bar-idle">
        <Button size="compact-xs" variant="default" onClick={onToggleMode}>
          Playback
        </Button>
      </div>
    )
  }

  const {
    status,
    timeline,
    building,
    errorMessage,
    ready,
    activeFrame,
    activeFrameIndex,
    frameCount,
    playing,
    speed,
    positionMs,
    duration,
    handleScrub,
    jumpFrame,
    seekTo,
    setPlaying,
    setSpeed,
  } = playback

  const progressPercent =
    timeline && timeline.duration > 0
      ? Math.min(100, Math.max(0, (positionMs / timeline.duration) * 100))
      : 0

  return (
    <section aria-label="Game playback controls" className="playback-bar">
      <Group className="playback-bar-head" gap="xs" justify="space-between" wrap="wrap">
        <Group gap="xs" wrap="nowrap">
          {canReturnLive ? (
            <Button size="compact-xs" variant="default" onClick={onToggleMode}>
              ← Live
            </Button>
          ) : (
            <Text c="dimmed" fw={700} fz={11} lts="0.08em" tt="uppercase">
              Playback
            </Text>
          )}
          {activeFrame && (
            <Text c="dimmed" size="xs">
              {roundTurnLabel({ round: activeFrame.round, turn: activeFrame.turn })}
              {activeFrame.label ? ` · ${activeFrame.label}` : ''}
            </Text>
          )}
        </Group>
        {ready && (
          <Group gap={4} wrap="nowrap">
            <Text c="dimmed" size="xs">
              Speed
            </Text>
            {SPEEDS.map(option => (
              <Button
                aria-pressed={speed === option}
                key={option}
                size="compact-xs"
                variant={speed === option ? 'filled' : 'default'}
                onClick={() => setSpeed(option)}
              >
                {option}×
              </Button>
            ))}
          </Group>
        )}
      </Group>

      {building && (
        <div className="playback-bar-status" role="status">
          <Progress
            aria-label="Playback build progress"
            color="accent"
            size="sm"
            value={status?.progress_percent ?? 0}
          />
          <Text c="dimmed" size="xs">
            {status ? phaseProgressLabel(status.phase) : 'Loading playback'} ·{' '}
            {status?.progress_percent ?? 0}%
          </Text>
        </div>
      )}

      {errorMessage && (
        <Text c="var(--mantine-color-red-4)" my={4} size="xs">
          {errorMessage}
        </Text>
      )}

      {!building && !errorMessage && !ready && (
        <Text c="dimmed" mt={4} size="xs">
          No playback frames were recorded for this game yet.
        </Text>
      )}

      {ready && timeline && (
        <>
          <div className="playback-scrubber">
            <div aria-hidden className="playback-rail">
              <div className="playback-fill" style={{ width: `${progressPercent}%` }} />
              {timeline.ticks.map(tick => (
                <span
                  className="playback-tick"
                  key={`tick-${tick.index}`}
                  style={{ left: `${(tick.at / timeline.duration) * 100}%` }}
                />
              ))}
              {timeline.markers.map(marker => (
                <span
                  className={`playback-marker playback-seat-${marker.seat % 4}`}
                  key={`msg-${marker.id}`}
                  style={{ left: `${(marker.at / timeline.duration) * 100}%` }}
                />
              ))}
              <span className="playback-thumb" style={{ left: `${progressPercent}%` }} />
            </div>
            <input
              aria-label="Playback position"
              aria-valuetext={`${formatPlaybackTime(positionMs)} of ${formatPlaybackTime(
                duration,
              )}`}
              className="playback-range"
              max={timeline.duration}
              min={0}
              step={50}
              type="range"
              value={Math.min(positionMs, timeline.duration)}
              onChange={event => handleScrub(Number(event.target.value))}
            />
          </div>

          <Group gap="xs" justify="space-between" mt={4} wrap="wrap">
            <Group gap="xs" wrap="nowrap">
              <ActionIcon
                aria-label="Previous action"
                onClick={() => jumpFrame(-1)}
                size="lg"
                variant="default"
              >
                <svg aria-hidden fill="currentColor" height="16" viewBox="0 0 24 24" width="16">
                  <path d="M6 5h2v14H6zM19 5v14l-9-7z" />
                </svg>
              </ActionIcon>
              <ActionIcon
                aria-label={playing ? 'Pause playback' : 'Play playback'}
                color="accent"
                onClick={() => {
                  if (!playing && positionMs >= duration) seekTo(0)
                  setPlaying(value => !value)
                }}
                size="lg"
                variant="filled"
              >
                {playing ? (
                  <svg aria-hidden fill="currentColor" height="16" viewBox="0 0 24 24" width="16">
                    <path d="M7 5h4v14H7zM13 5h4v14h-4z" />
                  </svg>
                ) : (
                  <svg aria-hidden fill="currentColor" height="16" viewBox="0 0 24 24" width="16">
                    <path d="M7 5v14l12-7z" />
                  </svg>
                )}
              </ActionIcon>
              <ActionIcon
                aria-label="Next action"
                onClick={() => jumpFrame(1)}
                size="lg"
                variant="default"
              >
                <svg aria-hidden fill="currentColor" height="16" viewBox="0 0 24 24" width="16">
                  <path d="M16 5h2v14h-2zM5 5v14l9-7z" />
                </svg>
              </ActionIcon>
              <Text c="dimmed" size="xs" style={{ fontVariantNumeric: 'tabular-nums' }}>
                {formatPlaybackTime(positionMs)} / {formatPlaybackTime(duration)}
              </Text>
            </Group>
            <Text c="dimmed" size="xs">
              Action {activeFrameIndex + 1} of {frameCount}
            </Text>
          </Group>
        </>
      )}
    </section>
  )
}
