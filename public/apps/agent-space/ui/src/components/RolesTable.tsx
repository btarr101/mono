import {
  Badge,
  Button,
  Group,
  Table,
  Text,
  UnstyledButton,
  useMantineTheme,
} from '@mantine/core'

import type { AgentStatus } from '../api'
import { Panel } from './Panel'

const GONE_COLOR_STOPS = [
  ['blue', 6],
  ['indigo', 6],
  ['violet', 6],
  ['grape', 6],
  ['pink', 7],
  ['red', 8],
] as const

const GONE_RED_AT_SECONDS = 120

function parseHexColor(hex: string): [number, number, number] {
  const value = hex.replace('#', '')
  return [
    Number.parseInt(value.slice(0, 2), 16),
    Number.parseInt(value.slice(2, 4), 16),
    Number.parseInt(value.slice(4, 6), 16),
  ]
}

function goneColor(theme: ReturnType<typeof useMantineTheme>, seconds: number): string {
  const progress = Math.min(Math.max(seconds, 0) / GONE_RED_AT_SECONDS, 1)
  const scaled = progress * (GONE_COLOR_STOPS.length - 1)
  const lower = Math.min(Math.floor(scaled), GONE_COLOR_STOPS.length - 2)
  const mix = scaled - lower
  const [fromName, fromShade] = GONE_COLOR_STOPS[lower]
  const [toName, toShade] = GONE_COLOR_STOPS[lower + 1]
  const from = parseHexColor(theme.colors[fromName][fromShade])
  const to = parseHexColor(theme.colors[toName][toShade])
  const channels = from.map((channel, index) => Math.round(channel + (to[index] - channel) * mix))
  return `rgb(${channels[0]}, ${channels[1]}, ${channels[2]})`
}

// Badge clips both root and label by default, which lets a squeezed table column
// collapse the pill to an ellipsis. Let the label size the badge instead.
const STATE_BADGE_STYLES = {
  root: { overflow: 'visible' },
  label: { overflow: 'visible', whiteSpace: 'nowrap', textOverflow: 'clip' },
}

const RoleStateBadge = ({ agent }: { agent: AgentStatus }) => {
  const theme = useMantineTheme()
  if (agent.online) {
    return (
      <Badge variant="light" color="green" styles={STATE_BADGE_STYLES}>
        parked
      </Badge>
    )
  }
  const seconds = agent.gone_for_seconds ?? 0
  return (
    <Badge variant="light" color={goneColor(theme, seconds)} styles={STATE_BADGE_STYLES}>
      gone for {seconds}s
    </Badge>
  )
}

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
                  <RoleStateBadge agent={agent} />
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
