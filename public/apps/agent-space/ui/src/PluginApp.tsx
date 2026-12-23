import { Container, Group, Stack, Title } from '@mantine/core'
import { useState } from 'react'

import type { MessageBoardNotification } from './api'
import { MailLogTable } from './components/MailLogTable'
import { MessageBoard, type MessageBoardTarget } from './components/MessageBoard'
import { NotificationBell } from './components/NotificationBell'
import { RolesTable } from './components/RolesTable'
import { SendMailForm } from './components/SendMailForm'
import { useNotifications } from './hooks/useNotifications'
import { useTower } from './hooks/useTower'

export const RoostPluginApp = () => {
  const { tower, status, sending, requeuing, send, requeue } = useTower()
  const [to, setTo] = useState('')

  return (
    <Container fluid py="xl">
      <Stack gap="lg">
        <Title order={2}>Roost</Title>
        <RolesTable
          agents={tower.agents}
          requeuing={requeuing}
          onRequeue={role => void requeue(role)}
          onSelectRole={setTo}
        />
        <SendMailForm
          sending={sending}
          status={status}
          roles={tower.agents.map(agent => agent.role)}
          to={to}
          onToChange={setTo}
          onSend={send}
        />
        <MailLogTable messages={tower.messages} />
      </Stack>
    </Container>
  )
}

export const MessageBoardPluginApp = () => {
  const { tower } = useTower()
  const { notifications, dismiss } = useNotifications()
  const [target, setTarget] = useState<MessageBoardTarget | null>(null)

  function handleOpenNotification(notification: MessageBoardNotification) {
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
        <MessageBoard roles={tower.agents.map(agent => agent.role)} target={target} />
      </Stack>
    </Container>
  )
}
