import React, { useEffect, useRef, useState } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useNavigation, useRoute, type RouteProp } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { EmptyState } from '../components/EmptyState';
import { Icon } from '../components/Icon';
import { ProgressBar } from '../components/ProgressBar';
import { Screen } from '../components/Screen';
import { Section } from '../components/Section';
import { SettingRow } from '../components/SettingRow';
import type { RootStackParamList } from '../navigation/types';
import { useDownloads } from '../store/downloads';
import { useTheme } from '../theme/ThemeProvider';
import { radius, spacing, typography } from '../theme/tokens';
import { PROTOCOL_LABEL, STATUS_LABEL } from '../types/engine';
import {
  formatBytes,
  formatEta,
  formatSpeed,
  percentOf,
  progressOf,
  timeAgo,
} from '../utils/format';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

const HISTORY_LENGTH = 40;

/**
 * A short local history of the speed readings the engine already sends.
 * Nothing is measured again; the chart only draws the reported speed.
 */
function useSpeedHistory(id: string, speed: number): number[] {
  const [samples, setSamples] = useState<number[]>([]);
  const speedRef = useRef(speed);
  speedRef.current = speed;

  useEffect(() => {
    setSamples([]);
    const timer = setInterval(() => {
      setSamples(current => [...current, speedRef.current].slice(-HISTORY_LENGTH));
    }, 1000);
    return () => clearInterval(timer);
  }, [id]);

  return samples;
}

export function DownloadDetailsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const route = useRoute<RouteProp<RootStackParamList, 'Details'>>();
  const { colors } = useTheme();
  const { tasks, pause, resume, cancel, remove } = useDownloads();
  const task = tasks.find(item => item.id === route.params.id);
  const samples = useSpeedHistory(route.params.id, task?.speedBytesPerSec ?? 0);

  if (!task) {
    return (
      <Screen title="Download" onBack={() => navigation.goBack()}>
        <EmptyState
          icon="info"
          title="This task is gone"
          body="It was removed from the list. Go back to see the current downloads."
        />
      </Screen>
    );
  }

  const active = task.status === 'downloading' || task.status === 'connecting';
  const canResume =
    task.status === 'paused' || task.status === 'failed' || task.status === 'canceled';
  const percent = task.status === 'completed' ? 100 : percentOf(task);
  const peak = Math.max(1, ...samples);

  return (
    <Screen
      title={task.fileName}
      subtitle={`${PROTOCOL_LABEL[task.protocol]} · ${STATUS_LABEL[task.status]}`}
      onBack={() => navigation.goBack()}
    >
      <ScrollView contentContainerStyle={styles.content}>
        <View style={styles.headline}>
          <Text style={[styles.percent, { color: colors.text }]}>{percent}%</Text>
          <Text style={[styles.bytes, { color: colors.muted }]}>
            {formatBytes(task.downloadedBytes)}
            {task.totalBytes > 0 ? ` of ${formatBytes(task.totalBytes)}` : ''}
          </Text>
        </View>

        <ProgressBar
          progress={task.status === 'completed' ? 1 : progressOf(task)}
          height={6}
          color={task.status === 'failed' ? colors.danger : colors.primary}
          indeterminate={active && task.totalBytes <= 0}
        />

        <View style={styles.stats}>
          <Stat label="Speed" value={formatSpeed(task.speedBytesPerSec)} />
          <Stat label="Left" value={formatEta(task.etaSecs) || (percent === 100 ? 'Done' : '—')} />
          <Stat label="Links" value={`${task.activeConnections}/${task.connections}`} />
          <Stat label="Size" value={task.totalBytes > 0 ? formatBytes(task.totalBytes) : '—'} />
        </View>

        <View style={[styles.card, { backgroundColor: colors.surface, borderColor: colors.border }]}>
          <Text style={[styles.cardTitle, { color: colors.muted }]}>SPEED HISTORY</Text>
          <View style={styles.chart}>
            {samples.length === 0 ? (
              <Text style={[styles.chartEmpty, { color: colors.faint }]}>
                Waiting for the first reading…
              </Text>
            ) : (
              samples.map((value, index) => (
                <View
                  key={index}
                  style={[
                    styles.bar,
                    {
                      height: Math.max(2, (value / peak) * 44),
                      backgroundColor: index === samples.length - 1 ? colors.primary : colors.border,
                    },
                  ]}
                />
              ))
            )}
          </View>
          <Text style={[styles.chartFoot, { color: colors.faint }]}>
            Peak {formatSpeed(peak)} over the last {HISTORY_LENGTH} seconds
          </Text>
        </View>

        {task.error ? (
          <View style={[styles.error, { borderColor: colors.danger, backgroundColor: colors.surface }]}>
            <Icon name="alert" size={18} color={colors.danger} />
            <View style={styles.errorTexts}>
              <Text style={[styles.errorTitle, { color: colors.danger }]}>Engine report</Text>
              <Text style={[styles.errorBody, { color: colors.muted }]}>{task.error}</Text>
            </View>
          </View>
        ) : null}

        <Section title="File">
          <SettingRow title="Name" value={task.fileName} />
          <SettingRow
            title="Saved to"
            description={task.destination}
            icon="folder"
          />
          <SettingRow title="Source" description={task.url} icon="link" />
          <SettingRow
            title="Resume support"
            value={task.supportsRanges ? 'Byte ranges' : 'Single stream'}
          />
          <SettingRow title="Added" value={timeAgo(task.addedAt)} icon="clock" />
        </Section>

        <Section title="Controls">
          {active ? (
            <SettingRow
              title="Pause"
              description="Stops at the current byte and keeps the segment map"
              icon="pause"
              onPress={() => void pause(task.id)}
            />
          ) : null}
          {canResume ? (
            <SettingRow
              title="Resume"
              description="Continues from the saved segment map"
              icon="play"
              onPress={() => void resume(task.id)}
            />
          ) : null}
          {active ? (
            <SettingRow
              title="Cancel transfer"
              icon="close"
              description="Stops the worker; the partial file stays"
              onPress={() => void cancel(task.id)}
            />
          ) : null}
          <SettingRow
            title="Remove from list"
            icon="trash"
            destructive
            onPress={() => {
              void remove(task.id);
              navigation.goBack();
            }}
          />
        </Section>

        <View style={styles.footerSpace} />
      </ScrollView>
    </Screen>
  );
}

function Stat({ label, value }: { label: string; value: string }): React.JSX.Element {
  const { colors } = useTheme();
  return (
    <View style={styles.stat}>
      <Text style={[styles.statLabel, { color: colors.faint }]}>{label}</Text>
      <Text style={[styles.statValue, { color: colors.text }]} numberOfLines={1}>
        {value}
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  content: {
    padding: spacing.lg,
    gap: spacing.lg,
  },
  headline: {
    gap: 2,
  },
  percent: {
    fontSize: 40,
    fontWeight: '600',
    letterSpacing: -1,
    fontVariant: ['tabular-nums'],
  },
  bytes: {
    ...typography.caption,
  },
  stats: {
    flexDirection: 'row',
    gap: spacing.md,
  },
  stat: {
    flex: 1,
    gap: 2,
  },
  statLabel: {
    ...typography.caption,
  },
  statValue: {
    ...typography.metric,
  },
  card: {
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.md,
    padding: spacing.md,
    gap: spacing.sm,
  },
  cardTitle: {
    ...typography.caption,
    letterSpacing: 0.8,
    fontWeight: '600',
  },
  chart: {
    height: 48,
    flexDirection: 'row',
    alignItems: 'flex-end',
    gap: 2,
  },
  bar: {
    flex: 1,
    borderRadius: 1,
    minWidth: 2,
  },
  chartEmpty: {
    ...typography.caption,
  },
  chartFoot: {
    ...typography.caption,
  },
  error: {
    flexDirection: 'row',
    gap: spacing.sm,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.md,
    padding: spacing.md,
  },
  errorTexts: {
    flex: 1,
    gap: 2,
  },
  errorTitle: {
    ...typography.label,
  },
  errorBody: {
    ...typography.caption,
    lineHeight: 17,
  },
  footerSpace: {
    height: spacing.xl,
  },
});
