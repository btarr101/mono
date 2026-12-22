import { Alert, Box, Button, Code, Collapse, Group, Paper, Stack, Text } from '@mantine/core'
import { useState } from 'react'

import type { SeatMetadata } from '../api/types'
import { CopyButton } from './CopyButton'

interface HandoffPanelProps {
  gameId: string
  seatTokens: string[]
  seats: SeatMetadata[]
  watchUrl?: string
  showPrompts?: boolean
}

const seatAgentPrompt = (
  gameId: string,
  seat: SeatMetadata | undefined,
  seatIndex: number,
  token: string,
) => {
  const who = seat ? `${seat.player_name} (${seat.deck_name})` : `Seat ${seatIndex}`
  const origin = typeof window === 'undefined' ? '' : window.location.origin
  const watchUrl = `${origin}/games/${gameId}`
  const mcpUrl = `${origin}/mcp`
  return `You are seat ${seatIndex} — ${who} — in Agent Knights game ${gameId}.

Connect to the agent-knights MCP server over Streamable HTTP at ${mcpUrl} and use this seat token (secret):
${token}

Pass it as \`seat_token\` on seat tool calls (or \`token\` on viewer tools). Play the seat with the MCP tools:
- get_game_updates / get_game_actions: read pending decisions and updates
- submit_game_action: submit your choice (include a short thought on significant decisions)
- record_thought: journal your private reasoning
- send_game_message / pass_game_message_priority: table talk when a message round is open

The public table is watchable at ${watchUrl}.`
}

export const HandoffPanel = ({
  gameId,
  seatTokens,
  seats,
  watchUrl,
  showPrompts = false,
}: HandoffPanelProps) => {
  const [promptsOpen, setPromptsOpen] = useState(showPrompts)

  return (
    <Stack gap="sm">
      {watchUrl && (
        <Paper withBorder bg="var(--mantine-color-dark-6)" p="xs" radius="sm">
          <Group gap="xs" wrap="nowrap">
            <Text
              c="var(--mantine-color-accent-3)"
              ff="monospace"
              fz="xs"
              style={{ flex: 1, overflowWrap: 'anywhere' }}
            >
              {watchUrl}
            </Text>
            <CopyButton value={watchUrl} />
          </Group>
        </Paper>
      )}
      <Alert color="seat0" p="sm" variant="light">
        <Text c="dimmed" size="xs">
          <Text c="var(--mantine-color-dark-0)" component="b" fw={700}>
            Seat tokens are secrets.
          </Text>{' '}
          Anyone with a seat token can play that seat. The watch link is public — share it freely.
        </Text>
      </Alert>
      <Stack gap="xs">
        {seatTokens.map((token, index) => {
          const seat = seats[index]
          return (
            <Group
              bg="var(--mantine-color-dark-7)"
              gap="xs"
              key={`${token.slice(0, 8)}-${index}`}
              p="xs"
              style={{ borderRadius: 'var(--mantine-radius-sm)' }}
              wrap="nowrap"
            >
              <Text fw={600} size="xs" style={{ flex: 'none' }}>
                Seat {index}
                {seat ? ` · ${seat.player_name}` : ''}
              </Text>
              <Text
                c="dimmed"
                ff="monospace"
                fz="xs"
                style={{
                  flex: 1,
                  minWidth: 0,
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                }}
                title={token}
              >
                {token}
              </Text>
              <CopyButton value={token} />
            </Group>
          )
        })}
      </Stack>
      <Box>
        <Button
          aria-expanded={promptsOpen}
          justify="flex-start"
          px={0}
          size="compact-sm"
          variant="subtle"
          onClick={() => setPromptsOpen(open => !open)}
        >
          Agent prompt snippets
        </Button>
        <Collapse expanded={promptsOpen}>
          <Stack gap="sm" pt="xs">
            {seatTokens.map((token, index) => {
              const seat = seats[index]
              const prompt = seatAgentPrompt(gameId, seat, index, token)
              return (
                <Stack gap={4} key={`prompt-${index}`}>
                  <Group gap="xs" justify="space-between" wrap="nowrap">
                    <Text c="dimmed" fw={600} fz={11}>
                      Seat {index}
                      {seat ? ` · ${seat.player_name}` : ''}
                    </Text>
                    <CopyButton label="Copy prompt" value={prompt} />
                  </Group>
                  <Code block fz={11} style={{ whiteSpace: 'pre-wrap' }}>
                    {prompt}
                  </Code>
                </Stack>
              )
            })}
          </Stack>
        </Collapse>
      </Box>
    </Stack>
  )
}
