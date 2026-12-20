import { createTheme } from '@mantine/core'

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
    accent: [
      '#eaf8ff',
      '#d3f0ff',
      '#a8e2ff',
      '#7DD3FC',
      '#45bdea',
      '#1f9ecb',
      '#167ca1',
      '#14617d',
      '#124f66',
      '#0f3f52',
    ],
    dark: [
      '#F2EFE7',
      '#D8D4C9',
      '#B6B2A7',
      '#9B978C',
      '#7C8290',
      '#2A303C',
      '#1D222D',
      '#171B24',
      '#12151C',
      '#0F1117',
    ],
  },
  black: '#0F1117',
  white: '#F2EFE7',
})
