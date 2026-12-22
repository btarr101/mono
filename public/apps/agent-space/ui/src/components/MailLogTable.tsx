import { Badge, Code, Table, Text } from '@mantine/core'

import type { DeliveryState, MailEntry } from '../api'
import { Panel } from './Panel'

export type MailLogTableProps = {
  messages: MailEntry[]
}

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

export const MailLogTable = ({ messages }: MailLogTableProps) => (
  <Panel title="Mail log">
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
          {messages.length === 0 ? (
            <Table.Tr>
              <Table.Td colSpan={5}>
                <Text c="dimmed">No mail yet.</Text>
              </Table.Td>
            </Table.Tr>
          ) : (
            messages.map(entry => (
              <Table.Tr key={`${entry.id}-${entry.recipient}`}>
                <Table.Td>
                  <Text size="sm" c="dimmed" textWrap="nowrap">
                    {entry.id}
                  </Text>
                </Table.Td>
                <Table.Td>
                  <Text size="sm" textWrap="nowrap">
                    {entry.from} → {entry.recipient || entry.to}
                  </Text>
                </Table.Td>
                <Table.Td>
                  {entry.subject && (
                    <Text size="sm" fw={600}>
                      {entry.subject}
                    </Text>
                  )}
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
                  <Text size="sm" textWrap="nowrap">
                    <Code>{entry.created_at}</Code>
                  </Text>
                </Table.Td>
              </Table.Tr>
            ))
          )}
        </Table.Tbody>
      </Table>
    </Table.ScrollContainer>
  </Panel>
)
