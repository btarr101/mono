import { Box, Group, Stack, Text, UnstyledButton } from '@mantine/core'

import type { GameObjectView } from '../api/types'
import { counterSummary } from '../game/game-format'
import { CardArt } from './CardArt'
import { EmptyZone } from './EmptyZone'
import { GameSheet } from './GameSheet'

interface ZoneModalProps {
  title: string
  subtitle?: string
  cards: GameObjectView[]
  emptyText: string
  onClose: () => void
  onSelectCard: (card: GameObjectView) => void
}

export const ZoneModal = ({
  title,
  subtitle,
  cards,
  emptyText,
  onClose,
  onSelectCard,
}: ZoneModalProps) => (
  <GameSheet opened title={title} onClose={onClose}>
    {subtitle && (
      <Text c="dimmed" fz={11} mb="sm" mt={-6}>
        {subtitle}
      </Text>
    )}
    {cards.length === 0 ? (
      <EmptyZone text={emptyText} />
    ) : (
      <Stack gap="xs">
        {cards.map((card, index) => {
          const counters = counterSummary(card.counters)
          const flags = [
            card.tapped ? 'tapped' : null,
            card.face_down ? 'face-down' : null,
            card.is_commander ? 'commander' : null,
          ].filter(Boolean)
          return (
            <UnstyledButton
              className="zone-card"
              key={`${card.object_id}-${index}`}
              p="xs"
              type="button"
              onClick={() => onSelectCard(card)}
            >
              <Group gap="sm" wrap="nowrap">
                <Box className="card-thumb" h={48} w={34}>
                  <CardArt faceDown={card.face_down} name={card.name} />
                </Box>
                <Box miw={0}>
                  <Text fw={600} size="sm">
                    {card.name}
                  </Text>
                  <Text c="dimmed" fz={11}>
                    {card.type_line || 'Card'}
                    {counters ? ` · ${counters}` : ''}
                    {flags.length > 0 ? ` · ${flags.join(' · ')}` : ''}
                  </Text>
                </Box>
              </Group>
            </UnstyledButton>
          )
        })}
      </Stack>
    )}
  </GameSheet>
)
