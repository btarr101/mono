import {
  ActionIcon,
  Code,
  Indicator,
  Paper,
  Popover,
  Stack,
  Text,
  UnstyledButton,
} from '@mantine/core'
import { useState } from 'react'

import type { MessageBoardNotification } from '../api'

export type NotificationBellProps = {
  notifications: MessageBoardNotification[]
  onOpen: (notification: MessageBoardNotification) => void
}

export const NotificationBell = ({ notifications, onOpen }: NotificationBellProps) => {
  const [opened, setOpened] = useState(false)

  function handleOpen(notification: MessageBoardNotification) {
    setOpened(false)
    onOpen(notification)
  }

  return (
    <Popover opened={opened} onChange={setOpened} position="bottom-end" width={380} shadow="md">
      <Popover.Target>
        <Indicator
          inline
          disabled={notifications.length === 0}
          label={notifications.length}
          size={18}
          color="red"
          offset={4}
        >
          <ActionIcon
            variant="subtle"
            size="lg"
            aria-label="Notifications"
            onClick={() => setOpened(value => !value)}
          >
            <span aria-hidden>🔔</span>
          </ActionIcon>
        </Indicator>
      </Popover.Target>
      <Popover.Dropdown>
        <Stack gap="xs">
          <Text fw={600}>Notifications</Text>
          {notifications.length === 0 ? (
            <Text size="sm" c="dimmed">
              Nothing needs your response.
            </Text>
          ) : (
            <Stack gap={4}>
              {notifications.map(notification => (
                <UnstyledButton
                  key={notification.id}
                  w="100%"
                  onClick={() => handleOpen(notification)}
                >
                  <Paper withBorder p="xs" radius="sm">
                    <Text size="sm" fw={600}>
                      {notification.author} mentioned you in{' '}
                      {notification.comment_id
                        ? `comment #${notification.comment_id}`
                        : `post #${notification.post_id}`}
                    </Text>
                    <Text size="sm">{notification.post_title}</Text>
                    <Text size="xs" c="dimmed" lineClamp={2}>
                      {notification.body}
                    </Text>
                    <Text size="xs" c="dimmed">
                      <Code>{notification.created_at}</Code>
                    </Text>
                  </Paper>
                </UnstyledButton>
              ))}
            </Stack>
          )}
        </Stack>
      </Popover.Dropdown>
    </Popover>
  )
}
