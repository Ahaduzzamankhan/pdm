import React, { useMemo } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useNavigation } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { Icon } from '../components/Icon';
import { PressableScale } from '../components/PressableScale';
import { Screen } from '../components/Screen';
import type { RootStackParamList } from '../navigation/types';
import { useDownloads } from '../store/downloads';
import { useTheme } from '../theme/ThemeProvider';
import { radius, spacing, typography } from '../theme/tokens';
import {
  CATEGORY_LABEL,
  categoryOf,
  formatBytes,
  type CategoryKey,
} from '../utils/format';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

const CATEGORIES: CategoryKey[] = [
  'videos',
  'music',
  'documents',
  'applications',
  'archives',
  'other',
];

export function CategoriesScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors } = useTheme();
  const { tasks } = useDownloads();

  const summary = useMemo(() => {
    const map = new Map<CategoryKey, { count: number; bytes: number }>();
    for (const key of CATEGORIES) {
      map.set(key, { count: 0, bytes: 0 });
    }
    for (const task of tasks) {
      const key = categoryOf(task.fileName);
      const entry = map.get(key) ?? { count: 0, bytes: 0 };
      entry.count += 1;
      entry.bytes += task.downloadedBytes;
      map.set(key, entry);
    }
    return map;
  }, [tasks]);

  return (
    <Screen title="Categories" subtitle="Grouped by file type">
      <ScrollView contentContainerStyle={styles.content}>
        <View style={styles.grid}>
          {CATEGORIES.map(key => {
            const entry = summary.get(key) ?? { count: 0, bytes: 0 };
            return (
              <PressableScale
                key={key}
                onPress={() =>
                  navigation.navigate('Tabs', {
                    screen: 'Downloads',
                    params: { category: key },
                  })
                }
                style={styles.cell}
                accessibilityLabel={`${CATEGORY_LABEL[key]}, ${entry.count} files`}
              >
                <View
                  style={[
                    styles.card,
                    { backgroundColor: colors.surface, borderColor: colors.border },
                  ]}
                >
                  <View style={[styles.iconBox, { backgroundColor: colors.surfaceAlt }]}>
                    <Icon
                      name={
                        key === 'videos'
                          ? 'play'
                          : key === 'music'
                            ? 'signal'
                            : key === 'documents'
                              ? 'info'
                              : key === 'applications'
                                ? 'grid'
                                : key === 'archives'
                                  ? 'folder'
                                  : 'link'
                      }
                      size={18}
                      color={colors.muted}
                    />
                  </View>
                  <Text style={[styles.label, { color: colors.text }]}>
                    {CATEGORY_LABEL[key]}
                  </Text>
                  <Text style={[styles.count, { color: colors.muted }]}>
                    {entry.count} {entry.count === 1 ? 'file' : 'files'}
                  </Text>
                  <Text style={[styles.bytes, { color: colors.faint }]}>
                    {formatBytes(entry.bytes)}
                  </Text>
                </View>
              </PressableScale>
            );
          })}
        </View>
        <Text style={[styles.note, { color: colors.faint }]}>
          Categories are read from the file name. Tapping one filters the download list; the
          engine is not restarted or reorganised.
        </Text>
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: {
    padding: spacing.lg,
    gap: spacing.lg,
  },
  grid: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    gap: spacing.md,
  },
  cell: {
    width: '47.5%',
    flexGrow: 1,
  },
  card: {
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.md,
    padding: spacing.md,
    gap: 4,
    minHeight: 122,
  },
  iconBox: {
    width: 34,
    height: 34,
    borderRadius: radius.sm,
    alignItems: 'center',
    justifyContent: 'center',
    marginBottom: spacing.xs,
  },
  label: {
    ...typography.label,
  },
  count: {
    ...typography.caption,
  },
  bytes: {
    ...typography.mono,
  },
  note: {
    ...typography.caption,
    lineHeight: 17,
  },
});
