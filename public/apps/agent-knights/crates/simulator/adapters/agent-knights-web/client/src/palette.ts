// Keep these values aligned with the CSS custom properties in styles/app.css.
export const palette = {
  ink: '#0f1117',
  ink2: '#12151c',
  surface: '#171b24',
  surface2: '#1d222d',
  line: '#262b36',
  text: '#f2efe7',
  muted: '#9b978c',
  dim: '#7c8290',
  accent: '#7dd3fc',
  live: '#4ade80',
  danger: '#e5484d',
  seat: ['#e8a33d', '#3fb6a8', '#9b7bf0', '#e0607e'],
} as const

export const accentScale = [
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
] as const

export const darkScale = [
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
] as const
