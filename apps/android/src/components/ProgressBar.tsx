import React, { useEffect } from 'react';
import { StyleSheet, View } from 'react-native';
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from 'react-native-reanimated';

import { useTheme } from '../theme/ThemeProvider';

interface ProgressBarProps {
  /** 0..1 */
  progress: number;
  height?: number;
  color?: string;
  indeterminate?: boolean;
}

/**
 * Animated progress bar. Only the width animates, so the layout never
 * reflows while a download reports progress four times a second.
 */
export function ProgressBar({
  progress,
  height = 4,
  color,
  indeterminate,
}: ProgressBarProps): React.JSX.Element {
  const { colors } = useTheme();
  const value = useSharedValue(Math.min(1, Math.max(0, progress)));

  useEffect(() => {
    const target = Math.min(1, Math.max(0, progress));
    value.value = withTiming(target, {
      duration: indeterminate ? 0 : 320,
      easing: Easing.out(Easing.quad),
    });
  }, [progress, indeterminate, value]);

  const fill = useAnimatedStyle(() => ({
    width: `${value.value * 100}%`,
    opacity: indeterminate ? 0.45 : 1,
  }));

  return (
    <View
      style={[styles.track, { height, backgroundColor: colors.surfaceAlt }]}
      accessibilityRole="progressbar"
      accessibilityValue={{ min: 0, max: 100, now: Math.round(progress * 100) }}
    >
      <Animated.View
        style={[styles.fill, { height, backgroundColor: color ?? colors.primary }, fill]}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  track: {
    width: '100%',
    borderRadius: 2,
    overflow: 'hidden',
  },
  fill: {
    borderRadius: 2,
  },
});
