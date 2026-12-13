import React from 'react';
import { Alert, ScrollView, StyleSheet, Switch, Text, View } from 'react-native';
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

type Navigation = NativeStackNavigationProp<RootStackParamList>;

export function GeneralSettingsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors } = useTheme();
  const { settings, update, reset } = useSettings();
  const { clearFinished, tasks } = useDownloads();
  const finished = tasks.filter(
    task => task.status === 'completed' || task.status === 'failed' || task.status === 'canceled',
  ).length;

  return (
    <Screen title="General" onBack={() => navigation.goBack()}>
      <ScrollView contentContainerStyle={styles.content}>
        <Section title="Behaviour">
          <SettingRow
            title="Start downloads immediately"
            description="Turn off to queue new links instead"
            right={
              <Switch
                value={settings.autoStart}
                onValueChange={value => update('autoStart', value)}
                trackColor={{ false: colors.surfaceAlt, true: colors.primary }}
                thumbColor={colors.surface}
              />
            }
          />
          <SettingRow
            title="Clipboard detection"
            description="Offer a link that is already on the clipboard"
            right={
              <Switch
                value={settings.clipboardDetection}
                onValueChange={value => update('clipboardDetection', value)}
                trackColor={{ false: colors.surfaceAlt, true: colors.primary }}
                thumbColor={colors.surface}
              />
            }
          />
        </Section>

        <Section title="Data">
          <SettingRow
            title="Clear finished tasks"
            description={`${finished} finished ${finished === 1 ? 'task' : 'tasks'} in the list`}
            icon="trash"
            onPress={() => void clearFinished()}
          />
          <SettingRow
            title="Reset preferences"
            description="Downloads and files are kept"
            icon="close"
            destructive
            onPress={() =>
              Alert.alert('Reset preferences?', 'Your tasks and files stay on disk.', [
                { text: 'Cancel', style: 'cancel' },
                { text: 'Reset', style: 'destructive', onPress: reset },
              ])
            }
          />
        </Section>

        <Text style={[styles.note, { color: colors.faint }]}>
          The engine stores its task list in app storage. Removing the app deletes that list and
          the partial files inside it.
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
