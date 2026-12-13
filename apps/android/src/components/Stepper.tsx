import React from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { useTheme } from '../theme/ThemeProvider';
import { radius, spacing, typography } from '../theme/tokens';
import { Icon } from './Icon';
import { PressableScale } from './PressableScale';

interface StepperProps {
  value: number;
  min: number;
  max: number;
  step?: number;
  suffix?: string;
  onChange: (value: number) => void;
}

/** Integer stepper used by the download and connection settings. */
export function Stepper({
  value,
  min,
  max,
  step = 1,
  suffix,
  onChange,
}: StepperProps): React.JSX.Element {
  const { colors } = useTheme();
  const set = (next: number) => onChange(Math.min(max, Math.max(min, next)));
  return (
    <View style={styles.row}>
      <PressableScale
        onPress={() => set(value - step)}
        disabled={value <= min}
        accessibilityLabel="Decrease"
      >
        <View
          style={[
            styles.button,
            { borderColor: colors.border, opacity: value <= min ? 0.4 : 1 },
          ]}
        >
          <View style={{ width: 12, height: 2, backgroundColor: colors.text }} />
        </View>
      </PressableScale>
      <Text style={[styles.value, { color: colors.text }]}>
        {value}
        {suffix ? <Text style={{ color: colors.muted }}>{` ${suffix}`}</Text> : null}
      </Text>
      <PressableScale
        onPress={() => set(value + step)}
        disabled={value >= max}
        accessibilityLabel="Increase"
      >
        <View
          style={[
            styles.button,
            { borderColor: colors.border, opacity: value >= max ? 0.4 : 1 },
          ]}
        >
          <Icon name="plus" size={14} color={colors.text} />
        </View>
      </PressableScale>
    </View>
  );
}

const styles = StyleSheet.create({
  row: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm,
  },
  button: {
    width: 30,
    height: 30,
    borderRadius: radius.sm,
    borderWidth: StyleSheet.hairlineWidth,
    alignItems: 'center',
    justifyContent: 'center',
  },
  value: {
    ...typography.metric,
    minWidth: 34,
    textAlign: 'center',
  },
});
