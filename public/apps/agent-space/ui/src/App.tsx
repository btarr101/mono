import {
  Badge,
  Button,
  Code,
  Container,
  Group,
  Paper,
  Stack,
  Table,
  Text,
  Textarea,
  TextInput,
  Title,
} from '@mantine/core'
import { useEffect, useState, type FormEvent } from 'react'

import { fetchState, notify, type DeliveryState, type MailEntry, type TowerState } from './api'

const emptyState: TowerState = { agents: [], messages: [] }

function stateColor(state: DeliveryState): string {
  switch (state) {
    case 'unread':
      return 'blue'
    case 'claimed':
      return 'yellow'
    case 'acked':
      return 'green'
    case 'needs_human':
      return 'orange'
  }
}

export function App() {
  const [tower, setTower] = useState<TowerState>(emptyState)
  const [from, setFrom] = useState('human')
  const [to, setTo] = useState('')
  const [subject, setSubject] = useState('')
  const [body, setBody] = useState('')
  const [status, setStatus] = useState<string | null>(null)
  const [sending, setSending] = useState(false)

  async function refresh() {
    try {
      setTower(await fetchState())
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error))
    }
  }

  useEffect(() => {
    void refresh()
    const events = new EventSource('/api/events')
    events.onmessage = () => void refresh()
    const timer = window.setInterval(() => void refresh(), 5000)
    return () => {
      events.close()
      window.clearInterval(timer)
    }
  }, [])

  async function send(event: FormEvent) {
    event.preventDefault()
    setSending(true)
    setStatus(null)
    try {
      await notify({ from, to, subject, body })
      setSubject('')
      setBody('')
      setStatus('Sent.')
      await refresh()
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error))
    } finally {
      setSending(false)
    }
  }

  return (
    <Container size="lg" py="xl">
      <Stack gap="lg">
        <Title order={2}>Control Tower</Title>

        <Paper withBorder radius="md" p="md">
          <Stack gap="sm">
            <Title order={4}>Roles</Title>
            <Table.ScrollContainer minWidth={560}>
              <Table striped highlightOnHover withTableBorder>
                <Table.Thead>
                  <Table.Tr>
                    <Table.Th>Role</Table.Th>
                    <Table.Th>State</Table.Th>
                    <Table.Th>Unread</Table.Th>
                    <Table.Th>In-flight</Table.Th>
                    <Table.Th>Needs human</Table.Th>
                  </Table.Tr>
                </Table.Thead>
                <Table.Tbody>
                  {tower.agents.length === 0 ? (
                    <Table.Tr>
                      <Table.Td colSpan={5}>
                        <Text c="dimmed">No roles yet.</Text>
                      </Table.Td>
                    </Table.Tr>
                  ) : (
                    tower.agents.map((agent) => (
                      <Table.Tr key={agent.role}>
                        <Table.Td>
                          <Text fw={600}>{agent.role}</Text>
                        </Table.Td>
                        <Table.Td>
                          <Badge variant="light" color={agent.online ? 'green' : 'gray'}>
                            {agent.online ? 'parked' : 'offline'}
                          </Badge>
                        </Table.Td>
                        <Table.Td>{agent.unread}</Table.Td>
                        <Table.Td>{agent.in_flight}</Table.Td>
                        <Table.Td>
                          <Text c={agent.needs_human > 0 ? 'orange' : 'dimmed'} fw={agent.needs_human > 0 ? 600 : 400}>
                            {agent.needs_human}
                          </Text>
                        </Table.Td>
                      </Table.Tr>
                    ))
                  )}
                </Table.Tbody>
              </Table>
            </Table.ScrollContainer>
          </Stack>
        </Paper>

        <Paper withBorder radius="md" p="md">
          <form onSubmit={send}>
            <Stack gap="sm">
              <Title order={4}>Send mail</Title>
              <Group grow align="flex-end">
                <TextInput label="From" value={from} onChange={(event) => setFrom(event.currentTarget.value)} />
                <TextInput
                  label="To"
                  placeholder="role or *"
                  required
                  value={to}
                  onChange={(event) => setTo(event.currentTarget.value)}
                />
                <TextInput
                  label="Subject"
                  placeholder="short topic"
                  required
                  value={subject}
                  onChange={(event) => setSubject(event.currentTarget.value)}
                />
              </Group>
              <Textarea
                label="Body"
                placeholder="message"
                minRows={3}
                autosize
                value={body}
                onChange={(event) => setBody(event.currentTarget.value)}
              />
              <Group justify="space-between">
                <Button type="submit" loading={sending}>
                  Send
                </Button>
                {status && (
                  <Text size="sm" c={status === 'Sent.' ? 'green' : 'red'}>
                    {status}
                  </Text>
                )}
              </Group>
            </Stack>
          </form>
        </Paper>

        <Paper withBorder radius="md" p="md">
          <Stack gap="sm">
            <Title order={4}>Mail log</Title>
            <Table.ScrollContainer minWidth={720}>
              <Table striped highlightOnHover withTableBorder>
                <Table.Thead>
                  <Table.Tr>
                    <Table.Th>#</Table.Th>
                    <Table.Th>From → To</Table.Th>
                    <Table.Th>Subject / body</Table.Th>
                    <Table.Th>State</Table.Th>
                    <Table.Th>Time</Table.Th>
                  </Table.Tr>
                </Table.Thead>
                <Table.Tbody>
                  {tower.messages.length === 0 ? (
                    <Table.Tr>
                      <Table.Td colSpan={5}>
                        <Text c="dimmed">No mail yet.</Text>
                      </Table.Td>
                    </Table.Tr>
                  ) : (
                    tower.messages.map((entry: MailEntry) => (
                      <Table.Tr key={`${entry.id}-${entry.recipient}`}>
                        <Table.Td>
                          <Text size="sm" c="dimmed">
                            {entry.id}
                          </Text>
                        </Table.Td>
                        <Table.Td>
                          <Text size="sm">
                            {entry.from} → {entry.recipient || entry.to}
                          </Text>
                        </Table.Td>
                        <Table.Td>
                          <Text size="sm" fw={600}>
                            {entry.subject}
                          </Text>
                          <Text size="sm" c="dimmed">
                            {entry.body}
                          </Text>
                        </Table.Td>
                        <Table.Td>
                          <Badge variant="light" color={stateColor(entry.state)}>
                            {entry.state}
                          </Badge>
                        </Table.Td>
                        <Table.Td>
                          <Code>{entry.created_at}</Code>
                        </Table.Td>
                      </Table.Tr>
                    ))
                  )}
                </Table.Tbody>
              </Table>
            </Table.ScrollContainer>
          </Stack>
        </Paper>
      </Stack>
    </Container>
  )
}
