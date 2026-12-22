import { ActionIcon, Anchor, Box, Button, Group, Image, Text } from '@mantine/core'
import { Link } from 'react-router'

import type { GameStatus } from '../api/types'
import { brand } from '../brand'
import { statusLabel } from './game-format'

interface GameHeaderProps {
  status: GameStatus
  thoughtsVisible: boolean
  onToggleThoughts: () => void
  onAdminClick: () => void
}

export const GameHeader = ({
  status,
  thoughtsVisible,
  onToggleThoughts,
  onAdminClick,
}: GameHeaderProps) => (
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
      <Group gap={6} wrap="nowrap">
        <Box
          bdrs="50%"
          bg={status === 'running' ? 'var(--mantine-color-live-5)' : 'var(--mantine-color-dark-4)'}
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
