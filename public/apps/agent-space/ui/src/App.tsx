import { Container, Stack, Tabs, Title } from '@mantine/core'
import { useState } from 'react'

import { MailLogTable } from './components/MailLogTable'
import { MessageBoard } from './components/MessageBoard'
import { RolesTable } from './components/RolesTable'
import { SendMailForm } from './components/SendMailForm'
import { useTower } from './hooks/useTower'

export const App = () => {
  const { tower, status, sending, requeuing, send, requeue } = useTower()
  const [to, setTo] = useState('')

  return (
    <Container fluid py="xl">
      <Stack gap="lg">
        <Title order={2}>Control Tower</Title>

        <Tabs defaultValue="roost" keepMounted>
          <Tabs.List>
            <Tabs.Tab value="roost">Roost</Tabs.Tab>
            <Tabs.Tab value="board">Message board</Tabs.Tab>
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
            <MessageBoard roles={tower.agents.map(agent => agent.role)} />
          </Tabs.Panel>
        </Tabs>
      </Stack>
    </Container>
  )
}
