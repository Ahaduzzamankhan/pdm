import React from 'react';
import { StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { useTheme } from '../theme/ThemeProvider';
import { hit, spacing, typography } from '../theme/tokens';
import { Icon } from './Icon';
import { PressableScale } from './PressableScale';

interface ScreenProps {
  title: string;
  subtitle?: string;
  onBack?: () => void;
  right?: React.ReactNode;
  children: React.ReactNode;
}

/** Shared page frame: safe area, compact header, hairline bottom edge. */
export function Screen({
  title,
  subtitle,
  onBack,
  right,
  children,
}: ScreenProps): React.JSX.Element {
  const { colors } = useTheme();
  const insets = useSafeAreaInsets();
  return (
    <View style={[styles.root, { backgroundColor: colors.bg }]}>
      <View
        style={[
          styles.header,
          {
            paddingTop: insets.top + spacing.sm,
            borderBottomColor: colors.border,
          },
        ]}
      >
        {onBack ? (
          <PressableScale
            onPress={onBack}
            accessibilityLabel="Go back"
            style={styles.back}
          >
            <View style={styles.backInner}>
              <View style={{ transform: [{ rotate: '90deg' }] }}>
                <Icon name="chevron" size={20} color={colors.text} />
              </View>
            </View>
          </PressableScale>
        ) : null}
        <View style={styles.titles}>
          <Text style={[styles.title, { color: colors.text }]} numberOfLines={1}>
            {title}
          </Text>
          {subtitle ? (
            <Text style={[styles.subtitle, { color: colors.muted }]} numberOfLines={1}>
              {subtitle}
            </Text>
          ) : null}
        </View>
        {right ?? null}
      </View>
      <View style={styles.body}>{children}</View>
    </View>
  );
}

const styles = StyleSheet.create({
  root: {
    flex: 1,
  },
  header: {
    flexDirection: 'row',
    alignItems: 'center',
    paddingHorizontal: spacing.lg,
    paddingBottom: spacing.md,
    borderBottomWidth: StyleSheet.hairlineWidth,
    gap: spacing.sm,
  },
  back: {
    marginLeft: -spacing.md,
  },
  backInner: {
    width: hit,
    height: hit,
    alignItems: 'center',
    justifyContent: 'center',
  },
  titles: {
    flex: 1,
    gap: 2,
  },
  title: {
    ...typography.title,
  },
  subtitle: {
    ...typography.caption,
  },
  body: {
    flex: 1,
  },
});
