import { Badge, Box, Button, Group, Stack, Text } from '@mantine/core'

import type { PublicPlayerState, StackObjectView } from '../api/types'
import { playerDisplayName, targetDisplayName } from '../game/game-format'
import { CardArt } from './CardArt'
import { EmptyZone } from './EmptyZone'
import { GameSheet } from './GameSheet'
import { ProseText } from './ProseText'

interface StackModalProps {
  onClose: () => void
  stack: StackObjectView[]
  players: PublicPlayerState[]
  objectNames: ReadonlyMap<number, string>
}

export const StackModal = ({ onClose, stack, players, objectNames }: StackModalProps) => {
  const ordered = stack.slice().reverse()
  return (
    <GameSheet
      opened
      headerExtra={
        <Button size="compact-xs" variant="default" onClick={onClose}>
          Hide
        </Button>
      }
      title="Stack"
      onClose={onClose}
    >
      {ordered.length === 0 && <EmptyZone text="The stack is empty." />}
      <Stack gap="md">
        {ordered.map((item, index) => {
          const controller = playerDisplayName(players, item.controller)
          return (
            <Group align="center" gap="sm" key={item.object_id} wrap="nowrap">
              <div className="stack-art">
                <CardArt name={item.name} />
              </div>
              <Box flex={1} miw={0}>
                <Group align="center" gap={6} wrap="wrap">
                  <Text component="b" fw={600} size="sm">
                    {item.name}
                  </Text>
                  <Badge
                    color={item.is_ability ? 'accent' : 'gray'}
                    size="xs"
                    tt="uppercase"
                    variant="light"
                  >
                    {item.is_ability ? 'Ability' : 'Spell'}
                  </Badge>
                  {index === 0 && (
                    <Badge color="accent" size="xs" tt="uppercase" variant="light">
                      Top of stack
                    </Badge>
                  )}
                </Group>
                {item.ability_text && (
                  <Text
                    c="var(--mantine-color-dark-0)"
                    lh={1.35}
                    mb={3}
                    mt={2}
                    size="xs"
                    style={{ whiteSpace: 'pre-line' }}
                  >
                    <ProseText players={players} text={item.ability_text} />
                  </Text>
                )}
                <Text c="dimmed" size="xs">
                  <ProseText players={players} text={controller} />
                  {item.targets.length > 0 && (
                    <>
                      {' → targets: '}
                      {item.targets.map((target, targetIndex) => (
                        <span key={`${item.object_id}-${targetIndex}`}>
                          {targetIndex > 0 && ', '}
                          <ProseText
                            players={players}
                            text={targetDisplayName(target, players, objectNames)}
                          />
                        </span>
                      ))}
                    </>
                  )}
                </Text>
              </Box>
            </Group>
          )
        })}
      </Stack>
    </GameSheet>
  )
}
