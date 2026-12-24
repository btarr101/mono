import { Button, Code, Group, Table, Text } from '@mantine/core'

import type { AgentRuntime, ManagedAgentStatus } from '../api'
import { Panel } from './Panel'
import { StateBadge } from './StateBadge'

function runtimeLabel(runtime: AgentRuntime): string {
  switch (runtime.state) {
    case 'unbound':
    case 'starting':
    case 'idle':
    case 'stopped':
    case 'dispatching':
    case 'busy':
    case 'error':
      return runtime.state
  }
}

function runtimeColor(runtime: AgentRuntime): string {
  switch (runtime.state) {
    case 'idle':
      return 'green'
    case 'busy':
    case 'dispatching':
      return 'yellow'
    case 'error':
      return 'red'
    case 'unbound':
    case 'starting':
    case 'stopped':
      return 'gray'
  }
}

export type AgentsTableProps = {
  agents: ManagedAgentStatus[]
  busyAgent: string | null
  onAction: (id: string, action: 'start' | 'stop' | 'remove') => void
  onSelect: (target: string) => void
}

export const AgentsTable = ({ agents, busyAgent, onAction, onSelect }: AgentsTableProps) => (
  <Panel title="Managed agents">
    <Table.ScrollContainer minWidth={820}>
      <Table striped highlightOnHover withTableBorder>
        <Table.Thead>
          <Table.Tr>
            <Table.Th>Agent</Table.Th>
            <Table.Th>Role</Table.Th>
            <Table.Th>Runtime</Table.Th>
            <Table.Th>Queue</Table.Th>
            <Table.Th>Thread</Table.Th>
            <Table.Th>Actions</Table.Th>
          </Table.Tr>
        </Table.Thead>
        <Table.Tbody>
          {agents.length === 0 ? (
            <Table.Tr>
              <Table.Td colSpan={6}>
                <Text c="dimmed">No managed agents yet.</Text>
              </Table.Td>
            </Table.Tr>
          ) : (
            agents.map(agent => (
              <Table.Tr key={agent.id}>
                <Table.Td>
                  <Text fw={600} size="sm">
                    {agent.display_name}
                  </Text>
                  <Text c="dimmed" size="xs">
                    {agent.id}
                  </Text>
                </Table.Td>
                <Table.Td>
                  {agent.role ? (
                    <Text
                      size="sm"
                      component="button"
                      style={{ cursor: 'pointer' }}
                      onClick={() => onSelect(agent.role ?? agent.id)}
                    >
                      {agent.role}
                    </Text>
                  ) : (
                    <Text c="dimmed" size="sm">
                      —
                    </Text>
                  )}
                </Table.Td>
                <Table.Td>
                  <StateBadge color={runtimeColor(agent.runtime)}>{runtimeLabel(agent.runtime)}</StateBadge>
                </Table.Td>
                <Table.Td>{agent.queue_depth}</Table.Td>
                <Table.Td>
                  {agent.thread_id ? (
                    <Code>{agent.thread_id.slice(0, 8)}</Code>
                  ) : (
                    <Text c="dimmed" size="sm">
                      no thread
                    </Text>
                  )}
                </Table.Td>
                <Table.Td>
                  <Group gap="xs">
                    <Button size="xs" variant="light" loading={busyAgent === agent.id} onClick={() => onAction(agent.id, 'start')}>
                      Start
                    </Button>
                    <Button size="xs" variant="light" color="yellow" loading={busyAgent === agent.id} onClick={() => onAction(agent.id, 'stop')}>
                      Stop
                    </Button>
                    <Button size="xs" variant="light" color="red" loading={busyAgent === agent.id} onClick={() => onAction(agent.id, 'remove')}>
                      Remove
                    </Button>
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
