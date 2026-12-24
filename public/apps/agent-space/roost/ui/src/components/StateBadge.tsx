import { Badge } from '@mantine/core'
import type { ReactNode } from 'react'

// Mantine Badge clips both root and label with overflow: hidden, which gives a
// squeezed table column a zero min-content width and ellipsizes the text.
const STATE_BADGE_STYLES = {
  root: { overflow: 'visible' },
  label: { overflow: 'visible', whiteSpace: 'nowrap', textOverflow: 'clip' },
}

export type StateBadgeProps = {
  color: string
  children: ReactNode
}

export const StateBadge = ({ color, children }: StateBadgeProps) => (
  <Badge variant="light" color={color} styles={STATE_BADGE_STYLES}>
    {children}
  </Badge>
)
