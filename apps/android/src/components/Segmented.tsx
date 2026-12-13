import React from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { useTheme } from '../theme/ThemeProvider';
import { radius, spacing, typography } from '../theme/tokens';
import { PressableScale } from './PressableScale';

interface SegmentedProps<T extends string> {
  options: Array<{ value: T; label: string }>;
  value: T;
  onChange: (value: T) => void;
}

/** Three-way choice, used by Appearance and download defaults. */
export function Segmented<T extends string>({
  options,
  value,
  onChange,
}: SegmentedProps<T>): React.JSX.Element {
  const { colors } = useTheme();
  return (
    <View style={[styles.group, { backgroundColor: colors.surfaceAlt }]}>
      {options.map(option => {
        const selected = option.value === value;
        return (
          <PressableScale
            key={option.value}
            onPress={() => onChange(option.value)}
            accessibilityLabel={option.label}
            style={styles.cell}
          >
            <View
              style={[
                styles.inner,
                selected && { backgroundColor: colors.surface, borderColor: colors.border },
              ]}
            >
              <Text
                style={[
                  styles.label,
                  { color: selected ? colors.text : colors.muted },
                ]}
              >
                {option.label}
              </Text>
            </View>
          </PressableScale>
        );
      })}
    </View>
  );
}

const styles = StyleSheet.create({
  group: {
    flexDirection: 'row',
    borderRadius: radius.md,
    padding: 3,
    gap: 2,
  },
  cell: {
    flex: 1,
  },
  inner: {
    height: 34,
    borderRadius: radius.sm,
    alignItems: 'center',
    justifyContent: 'center',
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: 'transparent',
    paddingHorizontal: spacing.xs,
  },
  label: {
    ...typography.label,
  },
});
