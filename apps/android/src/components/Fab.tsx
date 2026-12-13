import React from 'react';
import { StyleSheet, View } from 'react-native';

import { useTheme } from '../theme/ThemeProvider';
import { spacing } from '../theme/tokens';
import { Icon } from './Icon';
import { PressableScale } from './PressableScale';

interface FabProps {
  onPress: () => void;
  label?: string;
}

/** Floating add button. Flat fill, restrained shadow. */
export function Fab({ onPress, label = 'Add download' }: FabProps): React.JSX.Element {
  const { colors, dark } = useTheme();
  return (
    <View style={styles.wrapper} pointerEvents="box-none">
      <PressableScale
        onPress={onPress}
        accessibilityLabel={label}
        style={[
          styles.button,
          {
            backgroundColor: colors.primary,
            shadowOpacity: dark ? 0.35 : 0.18,
          },
        ]}
      >
        <View style={styles.inner}>
          <Icon name="plus" size={26} color={colors.onPrimary} />
        </View>
      </PressableScale>
    </View>
  );
}

const styles = StyleSheet.create({
  wrapper: {
    position: 'absolute',
    right: spacing.lg,
    bottom: spacing.lg,
  },
  button: {
    width: 56,
    height: 56,
    borderRadius: 28,
    shadowColor: '#000',
    shadowRadius: 10,
    shadowOffset: { width: 0, height: 4 },
    elevation: 6,
  },
  inner: {
    width: 56,
    height: 56,
    alignItems: 'center',
    justifyContent: 'center',
  },
});
