import React from 'react';
import { ScrollView, StyleSheet, Switch, Text, View } from 'react-native';
import { useNavigation } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { Screen } from '../../components/Screen';
import { Section } from '../../components/Section';
import { SettingRow } from '../../components/SettingRow';
import { Stepper } from '../../components/Stepper';
import type { RootStackParamList } from '../../navigation/types';
import { useSettings } from '../../store/settings';
import { useTheme } from '../../theme/ThemeProvider';
import { spacing, typography } from '../../theme/tokens';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

export function DownloadsSettingsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors } = useTheme();
  const { settings, update } = useSettings();

  return (
    <Screen
      title="Downloads"
      subtitle="Defaults for new links"
      onBack={() => navigation.goBack()}
    >
      <ScrollView contentContainerStyle={styles.content}>
        <Section
          title="Transfer"
          footnote="The engine clamps requests to 1–32 streams per download."
        >
          <SettingRow
            title="Connections per download"
            description="Parallel streams for one file"
            right={
              <Stepper
                value={settings.connectionsPerDownload}
                min={1}
                max={32}
                onChange={value => update('connectionsPerDownload', value)}
              />
            }
          />
          <SettingRow
            title="Start immediately"
            description="Turn off to add links as queued tasks"
            right={
              <Switch
                value={settings.autoStart}
                onValueChange={value => update('autoStart', value)}
                trackColor={{ false: colors.surfaceAlt, true: colors.primary }}
                thumbColor={colors.surface}
              />
            }
          />
        </Section>

        <Section title="Queue">
          <SettingRow
            title="Simultaneous downloads"
            description="How many tasks may run at once"
            right={
              <Stepper
                value={settings.maxConcurrent}
                min={1}
                max={16}
                onChange={value => update('maxConcurrent', value)}
              />
            }
          />
        </Section>

        <Text style={[styles.note, { color: colors.faint }]}>
          A download always keeps its own connection count. Changing the default affects the next
          link you add, not the tasks already running.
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
  note: {
    ...typography.caption,
    lineHeight: 17,
    paddingHorizontal: spacing.xs,
  },
  space: {
    height: spacing.xxl,
  },
});
