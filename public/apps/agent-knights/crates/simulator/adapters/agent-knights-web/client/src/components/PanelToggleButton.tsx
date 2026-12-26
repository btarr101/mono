import { ActionIcon } from '@mantine/core'

interface PanelToggleButtonProps {
  side: 'left' | 'right'
  collapsed: boolean
  label: string
  onToggle: () => void
}

const Chevron = ({ direction }: { direction: 'left' | 'right' }) => (
  <svg
    aria-hidden
    fill="none"
    height="14"
    stroke="currentColor"
    strokeLinecap="round"
    strokeLinejoin="round"
    strokeWidth="1.8"
    viewBox="0 0 24 24"
    width="14"
  >
    {direction === 'left' ? <path d="m14 6-6 6 6 6" /> : <path d="m10 6 6 6-6 6" />}
  </svg>
)

export const PanelToggleButton = ({ side, collapsed, label, onToggle }: PanelToggleButtonProps) => {
  const direction = side === 'left' ? (collapsed ? 'right' : 'left') : collapsed ? 'left' : 'right'

  return (
    <ActionIcon
      aria-expanded={!collapsed}
      aria-label={collapsed ? `Expand ${label}` : `Collapse ${label}`}
      className="panel-toggle"
      color="gray"
      size="sm"
      title={collapsed ? `Expand ${label}` : `Collapse ${label}`}
      variant="subtle"
      onClick={onToggle}
    >
      <Chevron direction={direction} />
    </ActionIcon>
  )
}
