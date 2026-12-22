import { Container, Group, Stack, Tabs, Text, Title } from '@mantine/core'
import { useState } from 'react'

import type { MessageBoardNotification } from './api'
import { MailLogTable } from './components/MailLogTable'
import { MessageBoard, type MessageBoardTarget } from './components/MessageBoard'
import { NotificationBell } from './components/NotificationBell'
import { RolesTable } from './components/RolesTable'
import { SendMailForm } from './components/SendMailForm'
import { useNotifications } from './hooks/useNotifications'
import { usePlugins } from './hooks/usePlugins'
import { useTower } from './hooks/useTower'

export const App = () => {
  const { tower, status, sending, requeuing, send, requeue } = useTower()
  const { notifications, dismiss } = useNotifications()
  const { plugins, error: pluginsError } = usePlugins()
  const [to, setTo] = useState('')
  const [tab, setTab] = useState('roost')
  const [boardTarget, setBoardTarget] = useState<MessageBoardTarget | null>(null)

  function handleOpenNotification(notification: MessageBoardNotification) {
    void dismiss(notification.id)
    setTab('board')
    setBoardTarget({
      postId: notification.post_id,
      commentId: notification.comment_id,
      key: notification.id,
    })
  }

  return (
    <Container fluid py="xl">
      <Stack gap="lg">
        <Group justify="space-between" align="center">
          <Title order={2}>Control Tower</Title>
          <NotificationBell notifications={notifications} onOpen={handleOpenNotification} />
        </Group>

        <Tabs value={tab} onChange={value => setTab(value ?? 'roost')} keepMounted>
          <Tabs.List>
            <Tabs.Tab value="roost">Roost</Tabs.Tab>
            <Tabs.Tab value="board">Message board</Tabs.Tab>
            {plugins.map(plugin => (
              <Tabs.Tab key={plugin.id} value={`plugin:${plugin.id}`}>
                {plugin.title}
              </Tabs.Tab>
            ))}
          </Tabs.List>
          <Tabs.Panel value="roost" pt="lg">
            <Stack gap="lg">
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
          </Tabs.Panel>
          <Tabs.Panel value="board" pt="lg">
            <MessageBoard roles={tower.agents.map(agent => agent.role)} target={boardTarget} />
          </Tabs.Panel>
          {plugins.map(plugin => (
            <Tabs.Panel key={plugin.id} value={`plugin:${plugin.id}`} pt="lg">
              {plugin.status === 'available' && plugin.ui_url ? (
                <iframe
                  title={plugin.title}
                  src={plugin.ui_url}
                  sandbox="allow-scripts allow-forms allow-same-origin"
                  referrerPolicy="no-referrer"
                  loading="lazy"
                  style={{ width: '100%', height: '75vh', border: 0 }}
                />
              ) : (
                <Text c="red">Plugin unavailable ({plugin.failure ?? 'unknown failure'}).</Text>
              )}
            </Tabs.Panel>
          ))}
        </Tabs>
        {pluginsError && <Text c="red" size="sm">Could not load runtime plugins: {pluginsError}</Text>}

      </Stack>
    </Container>
  )
}
