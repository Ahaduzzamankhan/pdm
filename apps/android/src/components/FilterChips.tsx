import React from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';

import { useTheme } from '../theme/ThemeProvider';
import { radius, spacing, typography } from '../theme/tokens';
import { PressableScale } from './PressableScale';

export type FilterKey = 'all' | 'active' | 'paused' | 'completed' | 'failed';

const FILTERS: Array<{ key: FilterKey; label: string }> = [
  { key: 'all', label: 'All' },
  { key: 'active', label: 'Active' },
  { key: 'paused', label: 'Paused' },
  { key: 'completed', label: 'Completed' },
  { key: 'failed', label: 'Failed' },
];

interface FilterChipsProps {
  value: FilterKey;
  counts: Record<FilterKey, number>;
  onChange: (value: FilterKey) => void;
}

export function FilterChips({ value, counts, onChange }: FilterChipsProps): React.JSX.Element {
  const { colors } = useTheme();
  return (
    <ScrollView
      horizontal
      showsHorizontalScrollIndicator={false}
      contentContainerStyle={styles.content}
    >
      {FILTERS.map(filter => {
        const selected = filter.key === value;
        return (
          <PressableScale
            key={filter.key}
            onPress={() => onChange(filter.key)}
            accessibilityLabel={`Show ${filter.label.toLowerCase()} downloads`}
          >
            <View
              style={[
                styles.chip,
                {
                  backgroundColor: selected ? colors.text : colors.surface,
                  borderColor: selected ? colors.text : colors.border,
                },
              ]}
            >
              <Text
                style={[
                  styles.label,
                  { color: selected ? colors.bg : colors.muted },
                ]}
              >
                {filter.label}
              </Text>
              {counts[filter.key] > 0 ? (
                <Text
                  style={[
                    styles.count,
                    { color: selected ? colors.bg : colors.faint },
                  ]}
                >
                  {counts[filter.key]}
                </Text>
              ) : null}
            </View>
          </PressableScale>
        );
      })}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  content: {
    gap: spacing.sm,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.sm,
  },
  chip: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 6,
    paddingHorizontal: spacing.md,
    height: 32,
    borderRadius: radius.sm,
    borderWidth: StyleSheet.hairlineWidth,
  },
  label: {
    ...typography.label,
  },
  count: {
    ...typography.caption,
  },
});
