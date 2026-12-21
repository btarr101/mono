import {
  Avatar,
  Box,
  Button,
  Center,
  Divider,
  Group,
  Select,
  Stack,
  Switch,
  Text,
} from '@mantine/core'
import type { ReactNode } from 'react'
import { Fragment, useMemo, useState } from 'react'

import type { HistoryEvent, PublicPlayerState } from '../api/types'
import { seatAvatar, seatTone } from '../brand'
import { formatClock, phaseLabel, playerDisplayName } from '../game/game-format'
import { ProseText } from './ProseText'

interface HistoryListProps {
  events: HistoryEvent[]
  players: PublicPlayerState[]
  showThoughts?: boolean
  allowThoughtToggle?: boolean
  hasOlder?: boolean
  loadingOlder?: boolean
  onLoadOlder?: () => void
}

const kindLabel = (kind: string) => {
  const spaced = kind.replace(/([a-z])([A-Z])/g, '$1 $2').replace(/[_-]+/g, ' ')
  return spaced.charAt(0).toUpperCase() + spaced.slice(1)
}

const visibilityLabel = (event: HistoryEvent) => {
  if (event.visibility.kind === 'seat') return `Seat ${event.visibility.seat}`
  if (event.visibility.kind === 'full_only') return 'Full only'
  return null
}

export const HistoryList = ({
  events,
  players,
  showThoughts = true,
  allowThoughtToggle = false,
  hasOlder = false,
  loadingOlder = false,
  onLoadOlder,
}: HistoryListProps) => {
  const [kindFilter, setKindFilter] = useState<string>('all')
  const [seatFilter, setSeatFilter] = useState<number | null>(null)
  const [includeThoughts, setIncludeThoughts] = useState(showThoughts)

  const kinds = useMemo(
    () =>
      Array.from(
        new Set(
          events.flatMap(event => (event.payload.type === 'game' ? [event.payload.kind] : [])),
        ),
      ).sort(),
    [events],
  )

  const ordered = useMemo(
    () => events.slice().sort((left, right) => right.seq - left.seq),
    [events],
  )

  const filtered = useMemo(
    () =>
      ordered.filter(event => {
        if (event.payload.type === 'thought_recorded') {
          if (!includeThoughts) return false
          if (kindFilter !== 'all' && kindFilter !== 'thoughts') return false
          return seatFilter === null || event.payload.seat === seatFilter
        }
        if (kindFilter === 'thoughts') return false
        if (kindFilter !== 'all' && event.payload.kind !== kindFilter) return false
        if (seatFilter !== null && event.payload.actor !== seatFilter) return false
        return true
      }),
    [ordered, includeThoughts, kindFilter, seatFilter],
  )

  const seatOptions = useMemo(
    () => [
      { value: 'all', label: 'All seats' },
      ...players.map(player => ({ value: String(player.seat), label: player.player_name })),
    ],
    [players],
  )

  const kindOptions = useMemo(
    () => [
      { value: 'all', label: 'All events' },
      ...(includeThoughts ? [{ value: 'thoughts', label: 'Thoughts' }] : []),
      ...kinds.map(kind => ({ value: kind, label: kindLabel(kind) })),
    ],
    [includeThoughts, kinds],
  )

  return (
    <Stack gap="sm">
      <Group align="flex-end" gap="sm" pb="sm" wrap="wrap">
        <Box flex="1 1 120px" miw={0}>
          <Select
            allowDeselect={false}
            checkIconPosition="right"
            data={seatOptions}
            label="Seat"
            size="xs"
            value={seatFilter === null ? 'all' : String(seatFilter)}
            onChange={value => setSeatFilter(!value || value === 'all' ? null : Number(value))}
          />
        </Box>
        <Box flex="1 1 120px" miw={0}>
          <Select
            allowDeselect={false}
            checkIconPosition="right"
            data={kindOptions}
            label="Type"
            size="xs"
            value={kindFilter}
            onChange={value => setKindFilter(value ?? 'all')}
          />
        </Box>
        {allowThoughtToggle && (
          <Switch
            checked={includeThoughts}
            label="Show thoughts"
            mb={6}
            size="xs"
            onChange={event => {
              const next = event.currentTarget.checked
              if (includeThoughts && kindFilter === 'thoughts') setKindFilter('all')
              setIncludeThoughts(next)
            }}
          />
        )}
      </Group>

      {filtered.length === 0 && (
        <Text c="dimmed" size="xs">
          No events match these filters.
        </Text>
      )}

      {filtered.map((event, index) => {
        const visibility = visibilityLabel(event)
        const row = (content: ReactNode) => (
          <Fragment key={event.seq}>
            {index > 0 && <Divider />}
            <Group align="flex-start" gap="sm" py="sm" wrap="nowrap">
              <Text
                c="var(--mantine-color-dark-3)"
                ff="monospace"
                fz={11}
                style={{ flex: 'none', paddingTop: 2 }}
              >
                {formatClock(event.occurred_at)}
              </Text>
              {content}
              {visibility && (
                <Text
                  c="var(--mantine-color-dark-3)"
                  fw={700}
                  fz={10}
                  lts="0.04em"
                  style={{ flex: 'none', marginLeft: 'auto', whiteSpace: 'nowrap' }}
                  tt="uppercase"
                >
                  {visibility}
                </Text>
              )}
            </Group>
          </Fragment>
        )

        if (event.payload.type === 'thought_recorded') {
          const payload = event.payload
          return row(
            <Box
              c="var(--mantine-color-dark-3)"
              flex={1}
              fs="italic"
              fz="sm"
              miw={0}
              style={{ overflowWrap: 'anywhere' }}
            >
              <Avatar
                alt=""
                mr={4}
                size={16}
                src={seatAvatar(payload.seat)}
                style={{ display: 'inline-flex', verticalAlign: '-3px' }}
              />
              <Text className={`pn pn-${seatTone(payload.seat)}`} component="b" fw={600}>
                {playerDisplayName(players, payload.seat)}
              </Text>{' '}
              <ProseText players={players} text={payload.text} />
            </Box>,
          )
        }

        const payload = event.payload
        const actorName = payload.actor === null ? null : playerDisplayName(players, payload.actor)
        const summaryMentionsActor =
          payload.actor !== null &&
          (payload.summary.includes(actorName ?? '') || payload.summary.includes('Seat'))
        const face = payload.phase ? phaseLabel(payload.phase) : null
        return row(
          <Box
            c="var(--mantine-color-dark-3)"
            flex={1}
            fz="sm"
            miw={0}
            style={{ overflowWrap: 'anywhere' }}
          >
            {payload.actor !== null && !summaryMentionsActor && (
              <>
                <Text className={`pn pn-${seatTone(payload.actor)}`} component="b" fw={600}>
                  {actorName}
                </Text>{' '}
              </>
            )}
            <ProseText
              cards={[payload.object, payload.source]}
              players={players}
              text={payload.summary}
            />
            {face && (
              <Text c="var(--mantine-color-dark-4)" component="span">
                {' '}
                · {face}
              </Text>
            )}
          </Box>,
        )
      })}

      {hasOlder && onLoadOlder && (
        <Center py="sm">
          <Button disabled={loadingOlder} size="compact-xs" variant="default" onClick={onLoadOlder}>
            {loadingOlder ? 'Loading…' : 'Load older events'}
          </Button>
        </Center>
      )}
    </Stack>
  )
}
