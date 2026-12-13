import React from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useNavigation } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { Screen } from '../../components/Screen';
import { Section } from '../../components/Section';
import { SettingRow } from '../../components/SettingRow';
import type { RootStackParamList } from '../../navigation/types';
import { useDownloads } from '../../store/downloads';
import { useSettings } from '../../store/settings';
import { useTheme } from '../../theme/ThemeProvider';
import { spacing, typography } from '../../theme/tokens';
import { formatBytes } from '../../utils/format';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

export function StorageSettingsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors } = useTheme();
  const { settings } = useSettings();
  const { tasks, clearFinished } = useDownloads();
  const finished = tasks.filter(
    task => task.status === 'completed' || task.status === 'failed' || task.status === 'canceled',
  );
  const received = tasks.reduce((sum, task) => sum + task.downloadedBytes, 0);

  return (
    <Screen title="Storage" onBack={() => navigation.goBack()}>
      <ScrollView contentContainerStyle={styles.content}>
        <Section title="Destination" footnote="Android scoped storage: the app writes only inside its own folder.">
          <SettingRow
            title="Download folder"
            description={settings.defaultDirectory || 'App storage'}
            icon="folder"
          />
          <SettingRow title="Used by tasks" value={formatBytes(received)} />
          <SettingRow title="Finished tasks" value={`${finished.length}`} />
        </Section>

        <Section title="Cleanup">
          <SettingRow
            title="Clear finished tasks"
            description="Removes list entries, not the downloaded files"
            icon="trash"
            onPress={() => void clearFinished()}
          />
        </Section>

        <View style={[styles.note, { backgroundColor: colors.surface, borderColor: colors.border }]}>
          <Text style={[styles.noteTitle, { color: colors.text }]}>Where files go</Text>
          <Text style={[styles.noteBody, { color: colors.muted }]}>
            The shared engine writes a `.pdm-part` file and renames it only after the bytes are
            verified. A completed file never overwrites an existing file: PDM picks
            {' "name (1).ext"'} instead.
          </Text>
        </View>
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
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 8,
    padding: spacing.md,
    gap: spacing.xs,
  },
  noteTitle: {
    ...typography.label,
  },
  noteBody: {
    ...typography.caption,
    lineHeight: 18,
  },
  space: {
    height: spacing.xxl,
  },
});
