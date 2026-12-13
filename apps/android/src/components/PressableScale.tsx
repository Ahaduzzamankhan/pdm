import React, { useCallback } from 'react';
import { Pressable, type StyleProp, type ViewStyle } from 'react-native';
import Animated, {
  useAnimatedStyle,
  useSharedValue,
  withSpring,
} from 'react-native-reanimated';

interface PressableScaleProps {
  onPress?: () => void;
  onLongPress?: () => void;
  disabled?: boolean;
  accessibilityLabel?: string;
  accessibilityHint?: string;
  style?: StyleProp<ViewStyle>;
  children: React.ReactNode;
}

const SPRING = { damping: 20, stiffness: 340, mass: 0.6 };

/**
 * Press feedback in one place: a small spring scale instead of a ripple
 * overlay. The spring is short enough for low-end devices.
 */
export function PressableScale({
  onPress,
  onLongPress,
  disabled,
  accessibilityLabel,
  accessibilityHint,
  style,
  children,
}: PressableScaleProps): React.JSX.Element {
  const scale = useSharedValue(1);
  const animated = useAnimatedStyle(() => ({ transform: [{ scale: scale.value }] }));

  const pressIn = useCallback(() => {
    scale.value = withSpring(0.97, SPRING);
  }, [scale]);

  const pressOut = useCallback(() => {
    scale.value = withSpring(1, SPRING);
  }, [scale]);

  return (
    <Animated.View style={[animated, style]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={accessibilityLabel}
        accessibilityHint={accessibilityHint}
        disabled={disabled}
        onPress={onPress}
        onLongPress={onLongPress}
        onPressIn={pressIn}
        onPressOut={pressOut}
        style={({ pressed }) => (pressed && disabled ? { opacity: 0.6 } : null)}
      >
        {children}
      </Pressable>
    </Animated.View>
  );
}
