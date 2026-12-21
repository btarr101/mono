import { colorsTuple, createTheme, type MantineColorsTuple } from '@mantine/core'

const palette = {
  ink: '#0f1117',
  ink2: '#12151c',
  surface: '#171b24',
  surface2: '#1d222d',
  text: '#f2efe7',
  muted: '#9b978c',
  dim: '#7c8290',
  accent: '#7dd3fc',
  live: '#4ade80',
  danger: '#e5484d',
  seat: ['#e8a33d', '#3fb6a8', '#9b7bf0', '#e0607e'],
} as const

const accentScale: MantineColorsTuple = [
  '#eaf8ff',
  '#d3f0ff',
  '#a8e2ff',
  palette.accent,
  '#45bdea',
  '#1f9ecb',
  '#167ca1',
  '#14617d',
  '#124f66',
  '#0f3f52',
]

const darkScale: MantineColorsTuple = [
  palette.text,
  '#D8D4C9',
  '#B6B2A7',
  palette.muted,
  palette.dim,
  '#2A303C',
  palette.surface2,
  palette.surface,
  palette.ink2,
  palette.ink,
]

const dangerScale: MantineColorsTuple = [
  '#ffe3e4',
  '#ffc9cb',
  '#ff9a9d',
  '#f76d72',
  '#ef5b60',
  palette.danger,
  '#c93a3f',
  '#a82f33',
  '#862428',
  '#64191c',
]

export const theme = createTheme({
  primaryColor: 'accent',
  primaryShade: 3,
  defaultRadius: 'md',
  // Brand accent is light; force filled buttons/badges onto dark ink text.
  autoContrast: true,
  fontFamily: 'Inter, ui-sans-serif, system-ui, sans-serif',
  fontFamilyMonospace: 'JetBrains Mono, ui-monospace, monospace',
  headings: {
    fontFamily: 'Inter, ui-sans-serif, system-ui, sans-serif',
    fontWeight: '800',
  },
  colors: {
    accent: accentScale,
    dark: darkScale,
    live: colorsTuple(palette.live),
    danger: dangerScale,
    seat0: colorsTuple(palette.seat[0]),
    seat1: colorsTuple(palette.seat[1]),
    seat2: colorsTuple(palette.seat[2]),
    seat3: colorsTuple(palette.seat[3]),
  },
  black: palette.ink,
  white: palette.text,
})
