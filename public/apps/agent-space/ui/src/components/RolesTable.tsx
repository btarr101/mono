import { Badge, Button, Group, Table, Text, UnstyledButton } from '@mantine/core'

import type { AgentStatus } from '../api'
import { Panel } from './Panel'

export type RolesTableProps = {
  agents: AgentStatus[]
  requeuing: string | null
  onRequeue: (role: string) => void
  onSelectRole: (role: string) => void
}

export const RolesTable = ({ agents, requeuing, onRequeue, onSelectRole }: RolesTableProps) => (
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
                  <UnstyledButton fw={600} onClick={() => onSelectRole(agent.role)}>
                    {agent.role}
                  </UnstyledButton>
                </Table.Td>
                <Table.Td>
                  <Badge variant="light" color={agent.online ? 'green' : 'gray'}>
                    {agent.online ? 'parked' : 'offline'}
                  </Badge>
                </Table.Td>
                <Table.Td>{agent.unread}</Table.Td>
                <Table.Td>{agent.in_flight}</Table.Td>
                <Table.Td>
                  <Group gap="xs">
                    <Text
                      c={agent.needs_human > 0 ? 'orange' : 'dimmed'}
                      fw={agent.needs_human > 0 ? 600 : 400}
                    >
                      {agent.needs_human}
                    </Text>
                    {agent.needs_human > 0 && (
                      <Button
                        size="xs"
                        variant="light"
                        color="orange"
                        loading={requeuing === agent.role}
                        onClick={() => onRequeue(agent.role)}
                      >
                        Requeue
                      </Button>
                    )}
                  </Group>
                </Table.Td>
              </Table.Tr>
            ))
          )}
        </Table.Tbody>
      </Table>
    </Table.ScrollContainer>
  </Panel>
)
