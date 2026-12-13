import React from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useNavigation } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { Screen } from '../../components/Screen';
import { Section } from '../../components/Section';
import { Segmented } from '../../components/Segmented';
import type { RootStackParamList } from '../../navigation/types';
import { useTheme, type ThemeMode } from '../../theme/ThemeProvider';
import { radius, spacing, typography } from '../../theme/tokens';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

export function AppearanceSettingsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors, mode, setMode, dark } = useTheme();

  return (
    <Screen title="Appearance" onBack={() => navigation.goBack()}>
      <ScrollView contentContainerStyle={styles.content}>
        <Section title="Theme">
          <View style={styles.segmentWrapper}>
            <Segmented<ThemeMode>
              value={mode}
              onChange={setMode}
              options={[
                { value: 'system', label: 'System' },
                { value: 'light', label: 'Light' },
                { value: 'dark', label: 'Dark' },
              ]}
            />
          </View>
        </Section>

        <Section title="Preview">
          <View style={styles.palette}>
            {[colors.bg, colors.surface, colors.surfaceAlt, colors.border, colors.text, colors.primary].map(
              (color, index) => (
                <View key={index} style={styles.swatchCell}>
                  <View
                    style={[
                      styles.swatch,
                      { backgroundColor: color, borderColor: colors.border },
                    ]}
                  />
                  <Text style={[styles.swatchLabel, { color: colors.faint }]}>
                    {['Base', 'Surface', 'Alt', 'Border', 'Text', 'Accent'][index]}
                  </Text>
                </View>
              ),
            )}
          </View>
        </Section>

        <Text style={[styles.note, { color: colors.faint }]}>
          The {dark ? 'obsidian' : 'daylight'} palette matches the desktop app. System follows the
          Android setting. Nothing is reloaded: colors change in place.
        </Text>
        <View style={styles.space} />
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: {
    padding: spacing.lg,
    gap: spacing.xl,
  },
  segmentWrapper: {
    padding: spacing.md,
  },
  palette: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    gap: spacing.md,
    padding: spacing.md,
  },
  swatchCell: {
    alignItems: 'center',
    gap: 4,
    width: 52,
  },
  swatch: {
    width: 44,
    height: 44,
    borderRadius: radius.sm,
    borderWidth: StyleSheet.hairlineWidth,
  },
  swatchLabel: {
    ...typography.caption,
  },
  note: {
    ...typography.caption,
    lineHeight: 17,
    paddingHorizontal: spacing.xs,
  },
  space: {
    height: spacing.xxl,
  },
});
