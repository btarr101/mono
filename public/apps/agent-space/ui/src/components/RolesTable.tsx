import { Badge, Table, Text } from '@mantine/core'

import type { AgentStatus } from '../api'
import { Panel } from './Panel'

export type RolesTableProps = {
  agents: AgentStatus[]
}

export const RolesTable = ({ agents }: RolesTableProps) => (
  <Panel title="Roles">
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
          {agents.length === 0 ? (
            <Table.Tr>
              <Table.Td colSpan={5}>
                <Text c="dimmed">No roles yet.</Text>
              </Table.Td>
            </Table.Tr>
          ) : (
            agents.map(agent => (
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
  </Panel>
)
