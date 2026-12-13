import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { FlatList, StyleSheet, Text, View } from 'react-native';
import { useNavigation, useRoute, type RouteProp } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { DownloadRow } from '../components/DownloadRow';
import { EmptyState } from '../components/EmptyState';
import { Fab } from '../components/Fab';
import { FilterChips, type FilterKey } from '../components/FilterChips';
import { Icon } from '../components/Icon';
import { PressableScale } from '../components/PressableScale';
import { Screen } from '../components/Screen';
import { SearchField } from '../components/SearchField';
import { Section } from '../components/Section';
import { SettingRow } from '../components/SettingRow';
import { Sheet } from '../components/Sheet';
import type { RootStackParamList, TabsParamList } from '../navigation/types';
import { useDownloads } from '../store/downloads';
import { useTheme } from '../theme/ThemeProvider';
import { spacing, typography } from '../theme/tokens';
import type { DownloadTask } from '../types/engine';
import {
  CATEGORY_LABEL,
  categoryOf,
  formatBytes,
  formatSpeed,
  type CategoryKey,
} from '../utils/format';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

function matchesFilter(task: DownloadTask, filter: FilterKey): boolean {
  switch (filter) {
    case 'active':
      return task.status === 'downloading' || task.status === 'connecting';
    case 'paused':
      return task.status === 'paused' || task.status === 'queued';
    case 'completed':
      return task.status === 'completed';
    case 'failed':
      return task.status === 'failed' || task.status === 'canceled';
    default:
      return true;
  }
}

export function DownloadsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const route = useRoute<RouteProp<TabsParamList, 'Downloads'>>();
  const { colors } = useTheme();
  const {
    tasks,
    totalSpeed,
    activeCount,
    pause,
    resume,
    cancel,
    remove,
    clearFinished,
    error,
  } = useDownloads();

  const [filter, setFilter] = useState<FilterKey>('all');
  const [search, setSearch] = useState('');
  const [category, setCategory] = useState<CategoryKey | null>(route.params?.category ?? null);
  const [selected, setSelected] = useState<DownloadTask | null>(null);

  useEffect(() => {
    setCategory(route.params?.category ?? null);
  }, [route.params?.category]);

  // The selected row must follow engine events, not a stale copy.
  const selectedTask = useMemo(
    () => (selected ? tasks.find(task => task.id === selected.id) ?? selected : null),
    [selected, tasks],
  );

  const counts = useMemo<Record<FilterKey, number>>(
    () => ({
      all: tasks.length,
      active: tasks.filter(task => matchesFilter(task, 'active')).length,
      paused: tasks.filter(task => matchesFilter(task, 'paused')).length,
      completed: tasks.filter(task => matchesFilter(task, 'completed')).length,
      failed: tasks.filter(task => matchesFilter(task, 'failed')).length,
    }),
    [tasks],
  );

  const visible = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return tasks.filter(task => {
      if (!matchesFilter(task, filter)) {
        return false;
      }
      if (category && categoryOf(task.fileName) !== category) {
        return false;
      }
      if (!needle) {
        return true;
      }
      return (
        task.fileName.toLowerCase().includes(needle) ||
        task.url.toLowerCase().includes(needle)
      );
    });
  }, [tasks, filter, category, search]);

  const subtitle =
    activeCount > 0
      ? `${activeCount} active · ${formatSpeed(totalSpeed)}`
      : tasks.length > 0
        ? `${tasks.length} in the list`
        : 'Nothing downloading yet';

  const closeSheet = useCallback(() => setSelected(null), []);

  const run = useCallback(
    (action: () => void) => {
      action();
      closeSheet();
    },
    [closeSheet],
  );

  return (
    <Screen
      title="Downloads"
      subtitle={subtitle}
      right={
        tasks.some(task => task.status === 'completed' || task.status === 'failed') ? (
          <PressableScale
            onPress={() => void clearFinished()}
            accessibilityLabel="Clear finished downloads"
          >
            <View style={styles.headerButton}>
              <Icon name="trash" size={19} color={colors.muted} />
            </View>
          </PressableScale>
        ) : undefined
      }
    >
      <View style={styles.controls}>
        <View style={styles.searchWrap}>
          <SearchField value={search} onChangeText={setSearch} />
        </View>
        <FilterChips value={filter} counts={counts} onChange={setFilter} />
        {category ? (
          <View style={styles.categoryBar}>
            <Text style={[styles.categoryText, { color: colors.muted }]}>
              {CATEGORY_LABEL[category]} only
            </Text>
            <PressableScale onPress={() => setCategory(null)} accessibilityLabel="Clear category filter">
              <Text style={[styles.clearText, { color: colors.primary }]}>Show all</Text>
            </PressableScale>
          </View>
        ) : null}
        {error ? (
          <Text style={[styles.error, { color: colors.danger }]} numberOfLines={3}>
            {error}
          </Text>
        ) : null}
      </View>

      <FlatList
        data={visible}
        keyExtractor={item => item.id}
        contentContainerStyle={styles.list}
        ItemSeparatorComponent={() => <View style={{ height: spacing.sm }} />}
        ListEmptyComponent={
          tasks.length === 0 ? (
            <EmptyState
              icon="download"
              title="No downloads yet"
              body="Add a link with the button below. The shared Rust engine handles HTTP, FTP, FTPS, SFTP and torrents."
            />
          ) : (
            <EmptyState
              icon="search"
              title="No matching downloads"
              body="Change the filter or the search text to see other tasks."
            />
          )
        }
        renderItem={({ item, index }) => (
          <DownloadRow
            task={item}
            index={index}
            onOpen={() => navigation.navigate('Details', { id: item.id })}
            onAction={() => setSelected(item)}
          />
        )}
        ListFooterComponent={
          tasks.length > 0 ? (
            <Text style={[styles.footer, { color: colors.faint }]}>
              {formatBytes(tasks.reduce((sum, task) => sum + task.downloadedBytes, 0))} received
            </Text>
          ) : null
        }
      />

      <Fab onPress={() => navigation.navigate('Add')} />

      <Sheet
        visible={selectedTask !== null}
        title={selectedTask?.fileName}
        onClose={closeSheet}
      >
        {selectedTask ? (
          <Section>
            {selectedTask.status === 'downloading' || selectedTask.status === 'connecting' ? (
              <SettingRow
                title="Pause"
                icon="pause"
                onPress={() => run(() => void pause(selectedTask.id))}
              />
            ) : selectedTask.status !== 'completed' ? (
              <SettingRow
                title="Resume"
                icon="play"
                description="Continues from the bytes already on disk."
                onPress={() => run(() => void resume(selectedTask.id))}
              />
            ) : null}
            <SettingRow
              title="Open details"
              icon="info"
              onPress={() =>
                run(() => navigation.navigate('Details', { id: selectedTask.id }))
              }
            />
            {selectedTask.status === 'downloading' || selectedTask.status === 'connecting' ? (
              <SettingRow
                title="Cancel transfer"
                icon="close"
                description="Keeps the partial file for a later resume."
                onPress={() => run(() => void cancel(selectedTask.id))}
              />
            ) : null}
            <SettingRow
              title="Remove from list"
              icon="trash"
              destructive
              onPress={() => run(() => void remove(selectedTask.id))}
            />
          </Section>
        ) : null}
      </Sheet>
    </Screen>
  );
}

const styles = StyleSheet.create({
  controls: {
    gap: spacing.sm,
    paddingTop: spacing.md,
  },
  searchWrap: {
    paddingHorizontal: spacing.lg,
  },
  categoryBar: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    paddingHorizontal: spacing.lg,
  },
  categoryText: {
    ...typography.caption,
  },
  clearText: {
    ...typography.label,
  },
  headerButton: {
    width: 40,
    height: 40,
    alignItems: 'center',
    justifyContent: 'center',
  },
  list: {
    paddingHorizontal: spacing.lg,
    paddingTop: spacing.sm,
    paddingBottom: 120,
    flexGrow: 1,
  },
  footer: {
    ...typography.caption,
    textAlign: 'center',
    marginTop: spacing.lg,
  },
  error: {
    ...typography.caption,
    paddingHorizontal: spacing.lg,
  },
});
