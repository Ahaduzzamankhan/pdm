import React from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { useTheme } from '../theme/ThemeProvider';
import { spacing, typography } from '../theme/tokens';
import { Icon, type IconName } from './Icon';
import { PressableScale } from './PressableScale';

interface SettingRowProps {
  title: string;
  description?: string;
  icon?: IconName;
  value?: string;
  right?: React.ReactNode;
  onPress?: () => void;
  destructive?: boolean;
}

export function SettingRow({
  title,
  description,
  icon,
  value,
  right,
  onPress,
  destructive,
}: SettingRowProps): React.JSX.Element {
  const { colors } = useTheme();
  const content = (
    <View style={styles.row}>
      {icon ? (
        <View style={[styles.iconBox, { backgroundColor: colors.surfaceAlt }]}>
          <Icon name={icon} size={17} color={destructive ? colors.danger : colors.muted} />
        </View>
      ) : null}
      <View style={styles.texts}>
        <Text
          style={[styles.title, { color: destructive ? colors.danger : colors.text }]}
          numberOfLines={1}
        >
          {title}
        </Text>
        {description ? (
          <Text style={[styles.description, { color: colors.muted }]}>{description}</Text>
        ) : null}
      </View>
      {value ? (
        <Text style={[styles.value, { color: colors.muted }]} numberOfLines={1}>
          {value}
        </Text>
      ) : null}
      {right ?? null}
      {onPress && !right ? <Icon name="chevron" size={16} color={colors.faint} /> : null}
    </View>
  );

  if (!onPress) {
    return content;
  }
  return (
    <PressableScale onPress={onPress} accessibilityLabel={title}>
      {content}
    </PressableScale>
  );
}

const styles = StyleSheet.create({
  row: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.md,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.md,
    minHeight: 52,
  },
  iconBox: {
    width: 30,
    height: 30,
    borderRadius: 6,
    alignItems: 'center',
    justifyContent: 'center',
  },
  texts: {
    flex: 1,
    gap: 2,
  },
  title: {
    ...typography.body,
  },
  description: {
    ...typography.caption,
    lineHeight: 16,
  },
  value: {
    ...typography.label,
    maxWidth: 150,
  },
});
