import { Container, Stack, Title } from '@mantine/core'
import { useState } from 'react'

import { MailLogTable } from './components/MailLogTable'
import { RolesTable } from './components/RolesTable'
import { SendMailForm } from './components/SendMailForm'
import { useTower } from './hooks/useTower'

export const App = () => {
  const { tower, status, sending, requeuing, send, requeue } = useTower()
  const [to, setTo] = useState('')

  return (
    <Container size="lg" py="xl">
      <Stack gap="lg">
        <Title order={2}>Control Tower</Title>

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
