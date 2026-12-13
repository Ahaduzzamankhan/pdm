import React from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { useTheme } from '../theme/ThemeProvider';
import { radius, spacing, typography } from '../theme/tokens';

interface SectionProps {
  title?: string;
  footnote?: string;
  children: React.ReactNode;
}

/** Grouped settings block. Separators are inserted between rows only. */
export function Section({ title, footnote, children }: SectionProps): React.JSX.Element {
  const { colors } = useTheme();
  const items = React.Children.toArray(children).filter(Boolean);
  return (
    <View style={styles.wrapper}>
      {title ? (
        <Text style={[styles.title, { color: colors.muted }]}>{title.toUpperCase()}</Text>
      ) : null}
      <View
        style={[
          styles.card,
          { backgroundColor: colors.surface, borderColor: colors.border },
        ]}
      >
        {items.map((item, index) => (
          <React.Fragment key={index}>
            {item}
            {index < items.length - 1 ? (
              <View style={[styles.divider, { backgroundColor: colors.border }]} />
            ) : null}
          </React.Fragment>
        ))}
      </View>
      {footnote ? (
        <Text style={[styles.footnote, { color: colors.faint }]}>{footnote}</Text>
      ) : null}
    </View>
  );
}

const styles = StyleSheet.create({
  wrapper: {
    gap: spacing.sm,
  },
  title: {
    ...typography.caption,
    letterSpacing: 0.8,
    fontWeight: '600',
    paddingHorizontal: spacing.xs,
  },
  card: {
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.md,
    overflow: 'hidden',
  },
  divider: {
    height: StyleSheet.hairlineWidth,
    marginLeft: spacing.lg,
  },
  footnote: {
    ...typography.caption,
    lineHeight: 17,
    paddingHorizontal: spacing.xs,
  },
});
