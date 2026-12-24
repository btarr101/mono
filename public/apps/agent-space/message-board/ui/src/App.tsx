import { Container, Group, Stack, Title } from '@mantine/core'
import { useState } from 'react'

import { MessageBoard, type MessageBoardTarget } from './components/MessageBoard'
import { NotificationBell } from './components/NotificationBell'
import { useNotifications } from './hooks/useNotifications'
import { useRoles } from './hooks/useRoles'

export const App = () => {
  const roles = useRoles()
  const { notifications, dismiss } = useNotifications()
  const [target, setTarget] = useState<MessageBoardTarget | null>(null)

  function handleOpenNotification(notification: (typeof notifications)[number]) {
    void dismiss(notification.id)
    setTarget({
      postId: notification.post_id,
      commentId: notification.comment_id,
      key: notification.id,
    })
  }

  return (
    <Container fluid py="xl">
      <Stack gap="lg">
        <Group justify="space-between" align="center">
          <Title order={2}>Message board</Title>
          <NotificationBell notifications={notifications} onOpen={handleOpenNotification} />
        </Group>
        <MessageBoard roles={roles} target={target} />
      </Stack>
    </Container>
  )
}
