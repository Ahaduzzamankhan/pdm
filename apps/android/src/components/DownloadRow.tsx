import React, { useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import Animated, { FadeInDown, FadeOutUp, Layout } from 'react-native-reanimated';

import { useTheme } from '../theme/ThemeProvider';
import { radius, spacing, typography } from '../theme/tokens';
import { PROTOCOL_LABEL, STATUS_LABEL, type DownloadTask } from '../types/engine';
import {
  extensionLabel,
  formatBytes,
  formatEta,
  formatSpeed,
  percentOf,
  progressOf,
  truncateMiddle,
} from '../utils/format';
import { Icon } from './Icon';
import { PressableScale } from './PressableScale';
import { ProgressBar } from './ProgressBar';

interface DownloadRowProps {
  task: DownloadTask;
  index: number;
  onOpen: () => void;
  onAction: () => void;
}

function statusColor(task: DownloadTask, palette: ReturnType<typeof useTheme>['colors']): string {
  switch (task.status) {
    case 'completed':
      return palette.success;
    case 'failed':
      return palette.danger;
    case 'paused':
      return palette.warning;
    default:
      return palette.primary;
  }
}

export function DownloadRow({
  task,
  index,
  onOpen,
  onAction,
}: DownloadRowProps): React.JSX.Element {
  const { colors } = useTheme();
  const [expanded, setExpanded] = useState(false);
  const tint = statusColor(task, colors);
  const done = task.status === 'completed';
  const failed = task.status === 'failed';
  const percent = done ? 100 : percentOf(task);
  const detail = done
    ? formatBytes(task.totalBytes || task.downloadedBytes)
    : failed
      ? task.error ?? 'The transfer stopped.'
      : `${formatBytes(task.downloadedBytes)}${
          task.totalBytes > 0 ? ` of ${formatBytes(task.totalBytes)}` : ''
        }`;

  return (
    <Animated.View
      entering={FadeInDown.delay(Math.min(index, 8) * 35).duration(220)}
      layout={Layout.duration(180)}
    >
      <PressableScale onPress={() => setExpanded(current => !current)} accessibilityLabel={task.fileName}>
        <View
          style={[
            styles.card,
            { backgroundColor: colors.surface, borderColor: colors.border },
          ]}
        >
          <View style={styles.top}>
            <View
              style={[
                styles.badge,
                { backgroundColor: colors.surfaceAlt, borderColor: colors.border },
              ]}
            >
              <Text style={[styles.badgeText, { color: colors.muted }]}>
                {extensionLabel(task.fileName)}
              </Text>
            </View>
            <View style={styles.names}>
              <Text style={[styles.name, { color: colors.text }]} numberOfLines={1}>
                {task.fileName}
              </Text>
              <View style={styles.metaRow}>
                <View style={[styles.dot, { backgroundColor: tint }]} />
                <Text style={[styles.meta, { color: colors.muted }]} numberOfLines={1}>
                  {STATUS_LABEL[task.status]} · {PROTOCOL_LABEL[task.protocol]}
                  {task.status === 'downloading' ? ` · ${formatSpeed(task.speedBytesPerSec)}` : ''}
                </Text>
              </View>
            </View>
            <Pressable
              onPress={onOpen}
              hitSlop={8}
              accessibilityRole="button"
              accessibilityLabel={`Details for ${task.fileName}`}
              style={styles.detailButton}
            >
              <Icon name="chevron" size={18} color={colors.faint} />
            </Pressable>
            <Pressable
              onPress={onAction}
              hitSlop={8}
              accessibilityRole="button"
              accessibilityLabel={`Actions for ${task.fileName}`}
              style={styles.actionButton}
            >
              <Icon name="sliders" size={18} color={colors.muted} />
            </Pressable>
          </View>

          <ProgressBar
            progress={done ? 1 : progressOf(task)}
            color={tint}
            indeterminate={task.status === 'connecting' && task.totalBytes <= 0}
          />

          <View style={styles.bottom}>
            <Text
              style={[styles.detail, { color: failed ? colors.danger : colors.muted }]}
              numberOfLines={1}
            >
              {detail}
            </Text>
            <Text style={[styles.percent, { color: colors.muted }]}>
              {task.status === 'downloading' && task.etaSecs !== null
                ? formatEta(task.etaSecs)
                : `${percent}%`}
            </Text>
          </View>

          {expanded ? (
            <Animated.View
              entering={FadeInDown.duration(160)}
              exiting={FadeOutUp.duration(120)}
              style={[styles.expanded, { borderTopColor: colors.border }]}
            >
              <Row label="Connections" value={`${task.activeConnections} of ${task.connections}`} />
              <Row label="Speed" value={formatSpeed(task.speedBytesPerSec)} />
              <Row label="Ranges" value={task.supportsRanges ? 'Supported' : 'Single stream'} />
              <Row label="Location" value={truncateMiddle(task.destination, 44)} />
            </Animated.View>
          ) : null}
        </View>
      </PressableScale>
    </Animated.View>
  );
}

function Row({ label, value }: { label: string; value: string }): React.JSX.Element {
  const { colors } = useTheme();
  return (
    <View style={styles.expandedRow}>
      <Text style={[styles.expandedLabel, { color: colors.faint }]}>{label}</Text>
      <Text style={[styles.expandedValue, { color: colors.text }]} numberOfLines={1}>
        {value}
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  card: {
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.md,
    padding: spacing.md,
    gap: spacing.sm,
  },
  top: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.md,
  },
  badge: {
    width: 38,
    height: 38,
    borderRadius: radius.sm,
    borderWidth: StyleSheet.hairlineWidth,
    alignItems: 'center',
    justifyContent: 'center',
  },
  badgeText: {
    ...typography.mono,
    fontWeight: '600',
  },
  names: {
    flex: 1,
    gap: 3,
  },
  name: {
    ...typography.body,
    fontWeight: '500',
  },
  metaRow: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 6,
  },
  dot: {
    width: 6,
    height: 6,
    borderRadius: 3,
  },
  meta: {
    ...typography.caption,
    flexShrink: 1,
  },
  detailButton: {
    padding: spacing.xs,
  },
  actionButton: {
    padding: spacing.xs,
    marginRight: -spacing.xs,
  },
  bottom: {
    flexDirection: 'row',
    justifyContent: 'space-between',
    gap: spacing.sm,
  },
  detail: {
    ...typography.caption,
    flex: 1,
  },
  percent: {
    ...typography.caption,
  },
  expanded: {
    borderTopWidth: StyleSheet.hairlineWidth,
    paddingTop: spacing.sm,
    gap: 6,
  },
  expandedRow: {
    flexDirection: 'row',
    justifyContent: 'space-between',
    gap: spacing.md,
  },
  expandedLabel: {
    ...typography.caption,
  },
  expandedValue: {
    ...typography.caption,
    flexShrink: 1,
    textAlign: 'right',
  },
});
