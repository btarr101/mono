import { ActionIcon, Avatar, Box, Group, Paper, Stack, Text } from '@mantine/core'

import type { GameMessage, PublicPlayerState } from '../api/types'
import { useNarration } from '../audio/narration-context'
import { seatAvatar } from '../brand'
import { formatClock, phaseLabel } from '../game/game-format'
import { ProseText } from './ProseText'

interface MessageListProps {
  messages: GameMessage[]
  players: PublicPlayerState[]
  emptyText?: string
}

const PlayIcon = () => (
  <svg aria-hidden fill="currentColor" height="14" viewBox="0 0 24 24" width="14">
    <path d="M8 5v14l11-7z" />
  </svg>
)

const StopIcon = () => (
  <svg aria-hidden fill="currentColor" height="12" viewBox="0 0 24 24" width="12">
    <rect height="14" rx="2" width="14" x="5" y="5" />
  </svg>
)

export const MessageList = ({
  messages,
  players,
  emptyText = 'No table talk yet.',
}: MessageListProps) => {
  const narration = useNarration()
  if (messages.length === 0) {
    return (
      <Text c="dimmed" size="xs">
        {emptyText}
      </Text>
    )
  }

  const ordered = messages.slice().sort((left, right) => right.message_id - left.message_id)
  const showVoice = narration.supported && narration.enabled

  return (
    <Stack aria-live="polite" aria-relevant="additions" gap="md">
      {ordered.map(message => {
        const isSpeaking = narration.speakingMessageId === message.message_id
        return (
          <Group align="flex-start" gap="sm" key={message.message_id} wrap="nowrap">
            <Avatar alt="" size={34} src={seatAvatar(message.seat)} />
            <Box flex={1} miw={0} style={{ overflowWrap: 'anywhere' }}>
              <Group align="baseline" gap="xs" wrap="wrap">
                <Text className={`pn pn-${message.seat % 4}`} fw={600} size="sm">
                  {message.player_name}
                </Text>
                <Text c="dimmed" fz="xs">
                  Round {message.round} · Turn {message.turn} · {phaseLabel(message.phase)} ·{' '}
                  {formatClock(message.created_at)}
                </Text>
                {showVoice && (
                  <ActionIcon
                    aria-label={
                      isSpeaking
                        ? `Stop voice for ${message.player_name}`
                        : `Play ${message.player_name}'s message in voice`
                    }
                    aria-pressed={isSpeaking}
                    className={`msg-voice-button${isSpeaking ? ' speaking' : ''}`}
                    size="sm"
                    title={isSpeaking ? 'Stop voice' : 'Play in voice'}
                    variant="subtle"
                    onClick={() => {
                      if (isSpeaking) narration.stop()
                      else narration.play(message)
                    }}
                  >
                    {isSpeaking ? <StopIcon /> : <PlayIcon />}
                  </ActionIcon>
                )}
              </Group>
              <Paper className={`msg-bubble${isSpeaking ? ' msg-speaking' : ''}`} mt={5}>
                <Text lh={1.5} size="sm">
                  <ProseText players={players} text={message.text} />
                </Text>
              </Paper>
            </Box>
          </Group>
        )
      })}
    </Stack>
  )
}
