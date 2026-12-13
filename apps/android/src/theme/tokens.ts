import type { TextStyle } from 'react-native';

/**
 * PDM mobile tokens — the same obsidian/daylight family as the desktop app.
 * Flat by design: hairline separators, small radii, no gradients, no glow.
 */

export interface Palette {
  bg: string;
  surface: string;
  surfaceAlt: string;
  border: string;
  text: string;
  muted: string;
  faint: string;
  primary: string;
  onPrimary: string;
  accent: string;
  onAccent: string;
  success: string;
  warning: string;
  danger: string;
  scrim: string;
}

export const darkPalette: Palette = {
  bg: '#121317',
  surface: '#16181E',
  surfaceAlt: '#1B1D24',
  border: '#262A33',
  text: '#E2E8F0',
  muted: '#94A3B8',
  faint: '#6B7280',
  primary: '#3B82F6',
  onPrimary: '#FFFFFF',
  accent: '#172554',
  onAccent: '#BFDBFE',
  success: '#10B981',
  warning: '#F59E0B',
  danger: '#F43F5E',
  scrim: 'rgba(0, 0, 0, 0.55)',
};

export const lightPalette: Palette = {
  bg: '#FFFFFF',
  surface: '#F9FAFB',
  surfaceAlt: '#F3F4F6',
  border: '#E5E7EB',
  text: '#111827',
  muted: '#6B7280',
  faint: '#9CA3AF',
  primary: '#2563EB',
  onPrimary: '#FFFFFF',
  accent: '#DBEAFE',
  onAccent: '#1E40AF',
  success: '#059669',
  warning: '#D97706',
  danger: '#E11D48',
  scrim: 'rgba(17, 24, 39, 0.45)',
};

export const spacing = {
  xs: 4,
  sm: 8,
  md: 12,
  lg: 16,
  xl: 24,
  xxl: 32,
} as const;

export const radius = {
  sm: 6,
  md: 8,
  lg: 10,
} as const;

// Numeric styles are typed so the tabular-figure array stays mutable, as
// React Native's TextStyle requires.
const metricText: TextStyle = {
  fontSize: 15,
  fontWeight: '500',
  fontVariant: ['tabular-nums'],
};

const monoText: TextStyle = {
  fontSize: 12,
  fontWeight: '400',
  fontVariant: ['tabular-nums'],
};

export const typography = {
  title: { fontSize: 24, fontWeight: '600' as const, letterSpacing: -0.4 },
  heading: { fontSize: 17, fontWeight: '600' as const },
  body: { fontSize: 15, fontWeight: '400' as const },
  label: { fontSize: 13, fontWeight: '500' as const },
  caption: { fontSize: 12, fontWeight: '400' as const },
  metric: metricText,
  mono: monoText,
} as const;

export const hit = 44;
