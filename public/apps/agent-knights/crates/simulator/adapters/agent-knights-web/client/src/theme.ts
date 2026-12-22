import { createTheme } from '@mantine/core'

import { accentScale, darkScale, palette } from './palette'

export const theme = createTheme({
  primaryColor: 'accent',
  primaryShade: 3,
  defaultRadius: 'md',
  fontFamily: 'Inter, ui-sans-serif, system-ui, sans-serif',
  fontFamilyMonospace: 'JetBrains Mono, ui-monospace, monospace',
  headings: {
    fontFamily: 'Inter, ui-sans-serif, system-ui, sans-serif',
    fontWeight: '800',
  },
  colors: {
    accent: [...accentScale],
    dark: [...darkScale],
  },
  black: palette.ink,
  white: palette.text,
})
