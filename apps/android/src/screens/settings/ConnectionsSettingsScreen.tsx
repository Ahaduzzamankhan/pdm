import React from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useNavigation } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { Screen } from '../../components/Screen';
import { Section } from '../../components/Section';
import { SettingRow } from '../../components/SettingRow';
import { Stepper } from '../../components/Stepper';
import type { RootStackParamList } from '../../navigation/types';
import { useDownloads } from '../../store/downloads';
import { useSettings } from '../../store/settings';
import { useTheme } from '../../theme/ThemeProvider';
import { spacing, typography } from '../../theme/tokens';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

export function ConnectionsSettingsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors } = useTheme();
  const { settings, update } = useSettings();
  const { tasks, activeCount } = useDownloads();
  const live = tasks.reduce((sum, task) => sum + task.activeConnections, 0);

  return (
    <Screen title="Connections" onBack={() => navigation.goBack()}>
      <ScrollView contentContainerStyle={styles.content}>
        <View style={[styles.summary, { backgroundColor: colors.surface, borderColor: colors.border }]}>
          <View style={styles.summaryCell}>
            <Text style={[styles.summaryValue, { color: colors.text }]}>{live}</Text>
            <Text style={[styles.summaryLabel, { color: colors.muted }]}>open sockets</Text>
          </View>
          <View style={[styles.summaryDivider, { backgroundColor: colors.border }]} />
          <View style={styles.summaryCell}>
            <Text style={[styles.summaryValue, { color: colors.text }]}>{activeCount}</Text>
            <Text style={[styles.summaryLabel, { color: colors.muted }]}>active tasks</Text>
          </View>
        </View>

        <Section
          title="Limits"
          footnote="Segment stealing and adaptive growth stay inside this ceiling."
        >
          <SettingRow
            title="Per download"
            description="Streams for one file"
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
            title="Simultaneous tasks"
            description="Downloads the queue may run"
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

        <Section title="Engine behaviour">
          <SettingRow title="Segment stealing" value="On" description="Moves work from stalled links" />
          <SettingRow title="Adaptive streams" value="On" description="Follows measured throughput" />
          <SettingRow title="TCP keep-alive" value="30 s" description="Detects half-open sockets" />
          <SettingRow title="Retry backoff" value="400 ms – 15 s" description="Exponential, with jitter" />
        </Section>

        <Text style={[styles.note, { color: colors.faint }]}>
          Torrents reconnect up to 20 times and keep their pieces, so a short network cut does not
          restart the file. FTP, FTPS and SFTP resume from the last saved offset.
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
  summary: {
    flexDirection: 'row',
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 8,
    paddingVertical: spacing.md,
  },
  summaryCell: {
    flex: 1,
    alignItems: 'center',
    gap: 2,
  },
  summaryDivider: {
    width: StyleSheet.hairlineWidth,
  },
  summaryValue: {
    fontSize: 22,
    fontWeight: '600',
    fontVariant: ['tabular-nums'],
  },
  summaryLabel: {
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
