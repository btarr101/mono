import {
  ActionIcon,
  Anchor,
  Box,
  Button,
  Group,
  Image,
  Popover,
  Slider,
  Stack,
  Switch,
  Text,
} from '@mantine/core'
import { Link } from 'react-router'

import type { GameStatus } from '../api/types'
import { useNarration } from '../audio/narration-context'
import { brand } from '../brand'
import { statusLabel } from './game-format'

interface GameHeaderProps {
  status: GameStatus
  thoughtsVisible: boolean
  onToggleThoughts: () => void
  onAdminClick: () => void
}

const SpeakerIcon = () => (
  <svg
    aria-hidden
    fill="none"
    height="15"
    stroke="currentColor"
    strokeLinecap="round"
    strokeLinejoin="round"
    strokeWidth="1.8"
    viewBox="0 0 24 24"
    width="15"
  >
    <path d="M4 9.5v5h3.5L12 18V6L7.5 9.5H4Z" />
    <path d="M15.5 9a4 4 0 0 1 0 6" />
    <path d="M18 6.5a7.5 7.5 0 0 1 0 11" />
  </svg>
)

const VoiceSettingsIcon = () => (
  <svg
    aria-hidden
    fill="none"
    height="15"
    stroke="currentColor"
    strokeLinecap="round"
    strokeWidth="1.8"
    viewBox="0 0 24 24"
    width="15"
  >
    <path d="M5 7h14M5 12h14M5 17h14" />
    <circle cx="9" cy="7" fill="currentColor" r="2" />
    <circle cx="15" cy="12" fill="currentColor" r="2" />
    <circle cx="11" cy="17" fill="currentColor" r="2" />
  </svg>
)

export const GameHeader = ({
  status,
  thoughtsVisible,
  onToggleThoughts,
  onAdminClick,
}: GameHeaderProps) => {
  const narration = useNarration()
  return (
    <Group
      className="topbar"
      component="header"
      flex="none"
      gap="sm"
      justify="space-between"
      pb={6}
      pt={12}
      px="md"
      wrap="nowrap"
    >
      <Group gap={10} miw={0} wrap="nowrap">
        <ActionIcon
          aria-label="Back to live tables"
          component={Link}
          size={32}
          title="Back to live tables"
          to="/"
          variant="default"
        >
          ←
        </ActionIcon>
        <Anchor c="var(--mantine-color-dark-0)" component={Link} to="/" underline="never">
          <Group gap={8} wrap="nowrap">
            <Image alt="" h={30} src={brand.logoMark} w={30} />
            <Text component="span" fw={800} fz={13} lts="1px">
              AGENT KNIGHTS
            </Text>
          </Group>
        </Anchor>
      </Group>
      <Group gap="sm" wrap="nowrap">
        <Button
          aria-pressed={thoughtsVisible}
          color="gray"
          leftSection={
            <svg
              aria-hidden
              fill="none"
              height="15"
              stroke="currentColor"
              strokeWidth="1.8"
              viewBox="0 0 24 24"
              width="15"
            >
              <path d="M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6Z" />
              <circle cx="12" cy="12" r="2.5" />
            </svg>
          }
          size="compact-sm"
          title={thoughtsVisible ? 'Hide thought bubbles' : 'Show thought bubbles'}
          variant="subtle"
          onClick={onToggleThoughts}
        >
          <Box component="span" display={{ base: 'none', xs: 'inline' }}>
            {thoughtsVisible ? 'Thoughts on' : 'Thoughts off'}
          </Box>
        </Button>
        {narration.supported ? (
          <Group gap={2} wrap="nowrap">
            <Button
              aria-pressed={narration.enabled}
              color="gray"
              leftSection={<SpeakerIcon />}
              size="compact-sm"
              title={narration.enabled ? 'Turn voice narration off' : 'Turn voice narration on'}
              variant="subtle"
              onClick={() => narration.setEnabled(!narration.enabled)}
            >
              <Box component="span" display={{ base: 'none', xs: 'inline' }}>
                {narration.enabled ? 'Voice on' : 'Voice off'}
              </Box>
            </Button>
            <Popover withinPortal position="bottom-end">
              <Popover.Target>
                <ActionIcon
                  aria-label="Voice settings"
                  disabled={!narration.enabled}
                  size="compact-sm"
                  title="Voice settings"
                  variant="subtle"
                >
                  <VoiceSettingsIcon />
                </ActionIcon>
              </Popover.Target>
              <Popover.Dropdown>
                <Stack gap="xs" miw={220}>
                  <Switch
                    checked={narration.autoplay}
                    label="Auto-play new messages"
                    size="sm"
                    onChange={event => narration.setAutoplay(event.currentTarget.checked)}
                  />
                  <Box>
                    <Text fw={600} fz="xs">
                      Rate {narration.rate.toFixed(2)}×
                    </Text>
                    <Slider
                      aria-label="Voice rate"
                      max={2}
                      min={0.5}
                      step={0.05}
                      value={narration.rate}
                      onChange={narration.setRate}
                    />
                  </Box>
                </Stack>
              </Popover.Dropdown>
            </Popover>
          </Group>
        ) : (
          <Button
            disabled
            size="compact-sm"
            title="Voice narration isn't available in this browser"
            variant="subtle"
          >
            <Box component="span" display={{ base: 'none', xs: 'inline' }}>
              No voice
            </Box>
          </Button>
        )}
        <Group gap={6} wrap="nowrap">
          <Box
            bdrs="50%"
            bg={
              status === 'running' ? 'var(--mantine-color-live-5)' : 'var(--mantine-color-dark-4)'
            }
            h={7}
            w={7}
          />
          <Text
            c={status === 'running' ? 'var(--mantine-color-live-5)' : 'var(--mantine-color-dark-4)'}
            fw={700}
            fz={11}
            lts="0.06em"
            tt="uppercase"
          >
            {statusLabel(status)}
          </Text>
        </Group>
        <Button size="compact-sm" variant="default" onClick={onAdminClick}>
          Admin
        </Button>
      </Group>
    </Group>
  )
}
