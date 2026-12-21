import {
  Avatar,
  Box,
  Button,
  Center,
  Chip,
  Divider,
  Group,
  ScrollArea,
  Stack,
  Text,
} from '@mantine/core'
import { Fragment, useEffect, useMemo, useRef, useState } from 'react'

import type { HistoryEvent, PublicPlayerState, ThoughtRecord } from '../api/types'
import { seatAvatar, seatTone } from '../brand'
import { buildThoughtStampIndex, playerDisplayName, thoughtStamp } from '../game/game-format'
import { GameSheet } from './GameSheet'
import { ProseText } from './ProseText'

interface ThoughtsModalProps {
  onClose: () => void
  players: PublicPlayerState[]
  thoughts: ThoughtRecord[]
  events: HistoryEvent[]
  initialSeat: number | null
  hasOlder?: boolean
  loadingOlder?: boolean
  onLoadOlder?: () => void
}

export const ThoughtsModal = ({
  onClose,
  players,
  thoughts,
  events,
  initialSeat,
  hasOlder = false,
  loadingOlder = false,
  onLoadOlder,
}: ThoughtsModalProps) => {
  const [seatFilter, setSeatFilter] = useState<number | null>(initialSeat)
  const listRef = useRef<HTMLDivElement>(null)
  const autoLoadedSeat = useRef<number | null | undefined>(undefined)

  const ordered = useMemo(
    () => thoughts.slice().sort((left, right) => right.thought_id - left.thought_id),
    [thoughts],
  )
  const filtered = useMemo(
    () => ordered.filter(thought => seatFilter === null || thought.seat === seatFilter),
    [ordered, seatFilter],
  )
  const stampIndex = useMemo(() => buildThoughtStampIndex(events), [events])
  const selectedName = seatFilter === null ? null : playerDisplayName(players, seatFilter)
  const title = selectedName ? `${selectedName}'s thoughts` : 'Thoughts'

  useEffect(() => {
    autoLoadedSeat.current = undefined
    listRef.current?.scrollTo({ top: 0 })
  }, [seatFilter])

  // A seat switch resets pagination; if the current window has no thoughts for
  // that seat yet, pull one older page automatically so the tab isn't empty.
  useEffect(() => {
    if (!hasOlder || loadingOlder || !onLoadOlder || filtered.length > 0) return
    if (autoLoadedSeat.current === seatFilter) return
    autoLoadedSeat.current = seatFilter
    onLoadOlder()
  }, [seatFilter, filtered.length, hasOlder, loadingOlder, onLoadOlder])

  const handleScroll = (y: number) => {
    const list = listRef.current
    if (!list || !hasOlder || loadingOlder || !onLoadOlder) return
    if (list.scrollHeight - y - list.clientHeight < 120) {
      onLoadOlder()
    }
  }

  return (
    <GameSheet opened title={title} onClose={onClose}>
      <Text c="dimmed" fz={11} mb="sm" mt={-6}>
        Private reasoning per seat — table talk lives in Talk.
      </Text>
      <Chip.Group
        multiple={false}
        value={seatFilter === null ? 'all' : String(seatFilter)}
        onChange={value => setSeatFilter(value === 'all' ? null : Number(value))}
      >
        <Group aria-label="Filter thoughts by seat" gap="xs" pb="sm" role="group">
          <Chip color="accent" size="xs" value="all">
            All seats
          </Chip>
          {players.map(player => (
            <Chip color="accent" key={player.seat} size="xs" value={String(player.seat)}>
              {player.player_name}
            </Chip>
          ))}
        </Group>
      </Chip.Group>
      <ScrollArea.Autosize
        mah="min(60vh, 520px)"
        pr={4}
        viewportRef={listRef}
        onScrollPositionChange={({ y }) => handleScroll(y)}
      >
        <Stack gap={0}>
          {filtered.length === 0 && !loadingOlder && (
            <Text c="dimmed" size="xs">
              {hasOlder
                ? 'No thoughts in the loaded window yet — load older thoughts.'
                : 'No thoughts recorded yet.'}
            </Text>
          )}
          {filtered.map((thought, index) => {
            const name = playerDisplayName(players, thought.seat)
            return (
              <Fragment key={thought.thought_id}>
                {index > 0 && <Divider />}
                <Group align="flex-start" gap="sm" py="sm" wrap="nowrap">
                  <Avatar alt="" size={34} src={seatAvatar(thought.seat)} />
                  <Box miw={0}>
                    <Group align="baseline" gap="xs" wrap="wrap">
                      <Text className={`pn pn-${seatTone(thought.seat)}`} fw={600} size="sm">
                        {name}
                      </Text>
                      <Text c="dimmed" fz="xs">
                        · {thoughtStamp(thought, stampIndex)}
                      </Text>
                    </Group>
                    <Text c="dimmed" fs="italic" mt={2} size="sm">
                      <ProseText players={players} text={thought.text} />
                    </Text>
                  </Box>
                </Group>
              </Fragment>
            )
          })}
          {loadingOlder && (
            <Text c="dimmed" size="xs">
              Loading older thoughts…
            </Text>
          )}
          {hasOlder && onLoadOlder && (
            <Center py="sm">
              <Button
                disabled={loadingOlder}
                size="compact-xs"
                variant="default"
                onClick={onLoadOlder}
              >
                {loadingOlder ? 'Loading…' : 'Load older thoughts'}
              </Button>
            </Center>
          )}
        </Stack>
      </ScrollArea.Autosize>
    </GameSheet>
  )
}
