import {
  Badge,
  Box,
  Button,
  Flex,
  Group,
  Paper,
  SegmentedControl,
  Skeleton,
  Stack,
  Text,
  Title,
} from '@mantine/core'
import { useState } from 'react'

import { cardFaceIndex } from '../api/cards'
import type { GameObjectView, PublicPlayerState } from '../api/types'
import { counterSummary, playerDisplayName } from '../game/game-format'
import { useCardDetails } from '../hooks/useCards'
import { CardArt } from './CardArt'
import { GameSheet } from './GameSheet'
import { ManaSymbol, ManaText } from './ManaSymbols'

interface CardDetailModalProps {
  card: GameObjectView
  count?: number
  players: PublicPlayerState[]
  onClose: () => void
  attachmentCards?: GameObjectView[]
  buffs?: string[]
}

const AttachmentItem = ({ attachment }: { attachment: GameObjectView }) => {
  const query = useCardDetails(attachment.name)
  const effect = query.data?.oracle_text ?? query.data?.type_line ?? attachment.type_line
  return (
    <Paper bg="var(--mantine-color-dark-7)" p="xs" radius="sm">
      <Group gap={9} wrap="nowrap">
        <Box className="card-thumb" h={42} w={30}>
          <CardArt faceDown={attachment.face_down} name={attachment.name} />
        </Box>
        <Box miw={0}>
          <Text fw={700} size="xs">
            {attachment.name}
          </Text>
          {effect && (
            <Text c="dimmed" fz={11} lh={1.35} lineClamp={2}>
              <ManaText text={effect} />
            </Text>
          )}
        </Box>
      </Group>
    </Paper>
  )
}

export const CardDetailModal = ({
  card,
  count = 1,
  players,
  onClose,
  attachmentCards = [],
  buffs = [],
}: CardDetailModalProps) => {
  const query = useCardDetails(card.name)
  const [faceChoice, setFaceChoice] = useState<number | null>(null)
  const details = query.data
  const faces = details?.card_faces ?? []
  const defaultFaceIndex = Math.max(0, cardFaceIndex(faces, card.name))
  const faceIndex = faceChoice ?? defaultFaceIndex
  const face = faces[faceIndex] ?? null

  const name = face?.name ?? details?.name ?? card.name
  const typeLine = face?.type_line ?? details?.type_line ?? card.type_line
  const manaCost = face?.mana_cost ?? details?.mana_cost ?? card.mana_cost
  const oracleText = face?.oracle_text ?? details?.oracle_text ?? null
  const counters = counterSummary(card.counters)

  const ownerName = playerDisplayName(players, card.owner)
  const controllerName = playerDisplayName(players, card.controller)

  const cardFacts: string[] = []
  if (card.power !== null && card.toughness !== null) {
    cardFacts.push(`${card.power}/${card.toughness}`)
  }
  if (details?.power && details.toughness) {
    const base = `${details.power}/${details.toughness}`
    const current = `${card.power ?? details.power}/${card.toughness ?? details.toughness}`
    if (base !== current) cardFacts.push(`Base ${base}`)
  }
  if (count > 1) cardFacts.push(`×${count} stack`)
  if (ownerName !== controllerName) cardFacts.push(`Owner ${ownerName}`)
  cardFacts.push(`Controlled by ${controllerName}`)
  const attachedTo = card.attached_to
  if (attachedTo?.kind === 'player') {
    cardFacts.push(`Attached to ${playerDisplayName(players, attachedTo.seat)}`)
  } else if (attachedTo?.kind === 'object') {
    cardFacts.push(`Attached to object ${attachedTo.object_id}`)
  }

  const stateFacts: string[] = []
  if (card.tapped) stateFacts.push('Tapped')
  if (card.face_down) stateFacts.push('Face-down')
  if (card.is_commander) stateFacts.push('Commander')
  if (counters) stateFacts.push(counters)

  const scryfallUrl = `https://scryfall.com/search?q=${encodeURIComponent(`!"${card.name}"`)}`

  return (
    <GameSheet opened title="Card" onClose={onClose}>
      <Flex align="flex-start" direction={{ base: 'column', lg: 'row' }} gap="md">
        <Box className="card-art">
          <CardArt faceName={name} name={card.name} variant="normal" />
        </Box>
        <Box flex={1} miw={0}>
          {faces.length > 1 && (
            <Flex justify={{ base: 'center', lg: 'flex-start' }} mb="sm">
              <SegmentedControl
                aria-label="Card faces"
                data={faces.map((candidate, index) => ({
                  value: String(index),
                  label: candidate.name,
                }))}
                size="xs"
                value={String(faceIndex)}
                onChange={value => setFaceChoice(Number(value))}
              />
            </Flex>
          )}
          <Title order={3} size="h4" ta={{ base: 'center', lg: 'left' }}>
            {name}
          </Title>
          <Text c="dimmed" fz="xs" mt={2} ta={{ base: 'center', lg: 'left' }}>
            {typeLine || 'Card'}
          </Text>
          {manaCost && (
            <Flex
              align="center"
              gap={3}
              justify={{ base: 'center', lg: 'flex-start' }}
              mt={8}
              wrap="wrap"
            >
              <ManaText text={manaCost} />
            </Flex>
          )}
          <Flex gap={6} justify={{ base: 'center', lg: 'flex-start' }} my="sm" wrap="wrap">
            {cardFacts.map((fact, index) => (
              <Badge
                color="gray"
                key={`${fact}-${index}`}
                radius="xl"
                size="sm"
                tt="none"
                variant="light"
              >
                {fact}
              </Badge>
            ))}
            {(details?.color_identity ?? []).map(color => (
              <Badge
                color="gray"
                key={color}
                px={5}
                radius="xl"
                title={`Color identity: ${color}`}
                variant="light"
              >
                <ManaSymbol symbol={color} />
              </Badge>
            ))}
          </Flex>
          <Paper bg="var(--mantine-color-dark-7)" mt="sm" p="sm" radius="md">
            {query.isPending ? (
              <Skeleton h={70} radius="sm" />
            ) : oracleText ? (
              <Text className="oracle-text" lh={1.5} size="sm" style={{ whiteSpace: 'pre-wrap' }}>
                <ManaText text={oracleText} />
              </Text>
            ) : (
              <Text c="dimmed" size="sm">
                {query.isError
                  ? 'Card details are unavailable from the catalog for this name.'
                  : 'No oracle text.'}
              </Text>
            )}
          </Paper>
          {attachmentCards.length > 0 && (
            <Stack gap="xs" mt="sm">
              <Text c="dimmed" fw={700} fz={10} lts="0.08em" tt="uppercase">
                Attached
              </Text>
              {attachmentCards.map(attachment => (
                <AttachmentItem attachment={attachment} key={attachment.object_id} />
              ))}
            </Stack>
          )}
          <Stack gap="xs" mt="sm">
            <Text c="dimmed" fw={700} fz={10} lts="0.08em" tt="uppercase">
              Buffs &amp; state
            </Text>
            <Flex gap={5} wrap="wrap">
              {buffs.length === 0 && stateFacts.length === 0 && (
                <Badge color="gray" radius="xl" size="sm" tt="none" variant="light">
                  No special state
                </Badge>
              )}
              {buffs.map((buff, index) => (
                <Badge
                  color="gray"
                  key={`buff-${buff}-${index}`}
                  radius="xl"
                  size="sm"
                  tt="none"
                  variant="light"
                >
                  {buff}
                </Badge>
              ))}
              {stateFacts.map((fact, index) => (
                <Badge
                  color="gray"
                  key={`state-${fact}-${index}`}
                  radius="xl"
                  size="sm"
                  tt="none"
                  variant="light"
                >
                  {fact}
                </Badge>
              ))}
            </Flex>
          </Stack>
          <Group gap="xs" mt="sm">
            <Button
              component="a"
              href={scryfallUrl}
              rel="noreferrer"
              size="compact-sm"
              target="_blank"
              variant="default"
            >
              View on Scryfall
            </Button>
          </Group>
        </Box>
      </Flex>
    </GameSheet>
  )
}
