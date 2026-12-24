import {
  Avatar,
  Box,
  Button,
  Center,
  Group,
  SegmentedControl,
  Select,
  Stack,
  Switch,
  Text,
} from '@mantine/core'
import type { ReactNode } from 'react'
import { useMemo, useState } from 'react'

import type { HistoryEvent, PublicPlayerState } from '../api/types'
import { seatAvatar, seatTone } from '../brand'
import { formatClock, phaseLabel, playerDisplayName } from '../game/game-format'
import { describeHistoryEvent, historyKindLabel, isPlayHistoryEvent } from '../game/history-format'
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

const visibilityLabel = (event: HistoryEvent) => {
  if (event.visibility.kind === 'seat') return `Seat ${event.visibility.seat}`
  if (event.visibility.kind === 'full_only') return 'Full only'
  return null
}

const groupHistoryRows = (events: HistoryEvent[]) => {
  const rows: Array<{ event: HistoryEvent; groupHeader: string | null }> = []
  let group: string | null = null
  for (const event of events) {
    if (event.payload.type !== 'game') {
      rows.push({ event, groupHeader: null })
      continue
    }
    const phase = event.payload.phase ? ` · ${phaseLabel(event.payload.phase)}` : ''
    const nextGroup = `Round ${event.payload.round} · Turn ${event.payload.turn}${phase}`
    rows.push({ event, groupHeader: nextGroup === group ? null : nextGroup })
    group = nextGroup
  }
  return rows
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
  const [engineMode, setEngineMode] = useState<'plays' | 'all'>('plays')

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
        if (
          kindFilter === 'all' &&
          engineMode === 'plays' &&
          !isPlayHistoryEvent(event.payload.category)
        ) {
          return false
        }
        return true
      }),
    [ordered, includeThoughts, kindFilter, seatFilter, engineMode],
  )

  const rows = useMemo(() => groupHistoryRows(filtered), [filtered])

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
      ...kinds.map(kind => ({ value: kind, label: historyKindLabel(kind) })),
    ],
    [includeThoughts, kinds],
  )

  return (
    <Stack gap={4}>
      <Group align="center" gap={6} pb={4} wrap="wrap">
        <Select
          allowDeselect={false}
          aria-label="Filter by seat"
          checkIconPosition="right"
          data={seatOptions}
          size="xs"
          value={seatFilter === null ? 'all' : String(seatFilter)}
          w={118}
          onChange={value => setSeatFilter(!value || value === 'all' ? null : Number(value))}
        />
        <Select
          allowDeselect={false}
          aria-label="Filter by event type"
          checkIconPosition="right"
          data={kindOptions}
          size="xs"
          value={kindFilter}
          w={140}
          onChange={value => setKindFilter(value ?? 'all')}
        />
        <SegmentedControl
          aria-label="Event detail level"
          data={[
            { value: 'plays', label: 'Plays' },
            { value: 'all', label: 'All' },
          ]}
          disabled={kindFilter !== 'all'}
          size="xs"
          value={engineMode}
          onChange={value => setEngineMode(value === 'all' ? 'all' : 'plays')}
        />
        {allowThoughtToggle && (
          <Switch
            checked={includeThoughts}
            label="Thoughts"
            size="xs"
            onChange={event => {
              const next = event.currentTarget.checked
              if (includeThoughts && kindFilter === 'thoughts') setKindFilter('all')
              setIncludeThoughts(next)
            }}
          />
        )}
      </Group>

      {rows.length === 0 && (
        <Text c="dimmed" size="xs">
          No events match these filters.
        </Text>
      )}

      {rows.map(({ event, groupHeader }) => {
        const visibility = visibilityLabel(event)
        const row = (content: ReactNode) => (
          <Box key={event.seq}>
            {groupHeader && (
              <Text
                c="var(--mantine-color-dark-3)"
                fw={700}
                fz={10}
                lts="0.05em"
                mb={2}
                mt={8}
                pt={4}
                tt="uppercase"
              >
                {groupHeader}
              </Text>
            )}
            <Group align="flex-start" gap={6} py={3} wrap="nowrap">
              <Text
                c="var(--mantine-color-dark-4)"
                ff="monospace"
                fz={10}
                style={{
                  flex: 'none',
                  paddingTop: 1,
                  fontVariantNumeric: 'tabular-nums',
                }}
              >
                {formatClock(event.occurred_at)}
              </Text>
              {content}
              {visibility && (
                <Text
                  c="var(--mantine-color-dark-3)"
                  fw={700}
                  fz={9}
                  lts="0.04em"
                  style={{
                    flex: 'none',
                    marginLeft: 'auto',
                    whiteSpace: 'nowrap',
                  }}
                  tt="uppercase"
                >
                  {visibility}
                </Text>
              )}
            </Group>
          </Box>
        )

        if (event.payload.type === 'thought_recorded') {
          const payload = event.payload
          return row(
            <Box
              c="var(--mantine-color-dark-3)"
              flex={1}
              fs="italic"
              fz={12}
              miw={0}
              style={{ overflowWrap: 'anywhere' }}
            >
              <Avatar
                alt=""
                mr={4}
                size={14}
                src={seatAvatar(payload.seat)}
                style={{ display: 'inline-flex', verticalAlign: '-2px' }}
              />
              <Text className={`pn pn-${seatTone(payload.seat)}`} component="b" fw={600}>
                {playerDisplayName(players, payload.seat)}
              </Text>{' '}
              <ProseText players={players} text={payload.text} />
            </Box>,
          )
        }

        const { text, cards } = describeHistoryEvent(event.payload, players)
        return row(
          <Box
            c="var(--mantine-color-dark-1)"
            flex={1}
            fz={12}
            lh={1.35}
            miw={0}
            style={{ overflowWrap: 'anywhere' }}
          >
            <ProseText cards={cards} players={players} text={text} />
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
