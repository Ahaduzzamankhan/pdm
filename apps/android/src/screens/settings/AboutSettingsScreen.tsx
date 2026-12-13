import React from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useNavigation } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { Screen } from '../../components/Screen';
import { Section } from '../../components/Section';
import { SettingRow } from '../../components/SettingRow';
import type { RootStackParamList } from '../../navigation/types';
import { useDownloads } from '../../store/downloads';
import { useTheme } from '../../theme/ThemeProvider';
import { spacing, typography } from '../../theme/tokens';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

export function AboutSettingsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors } = useTheme();
  const { info } = useDownloads();

  return (
    <Screen title="About PDM" onBack={() => navigation.goBack()}>
      <ScrollView contentContainerStyle={styles.content}>
        <View style={styles.brand}>
          <Text style={[styles.name, { color: colors.text }]}>Public Download Manager</Text>
          <Text style={[styles.tagline, { color: colors.muted }]}>
            One shared Rust engine. Android is one frontend of it.
          </Text>
        </View>

        <Section title="Engine">
          <SettingRow title="Engine version" value={info?.version ?? 'unavailable'} />
          <SettingRow title="Bridge API" value={info ? `v${info.apiVersion}` : '—'} />
          <SettingRow
            title="Protocols"
            description={info?.protocols.join(', ') ?? 'HTTP, FTP, FTPS, SFTP, BitTorrent'}
          />
          <SettingRow
            title="Default connections"
            value={info ? String(info.defaultConnections) : '8'}
          />
        </Section>

        <Section title="App">
          <SettingRow title="Version" value="0.3.0" />
          <SettingRow title="UI" value="React Native + TypeScript" />
          <SettingRow title="Runtime" value="Hermes" />
          <SettingRow title="License" value="MIT" />
        </Section>

        <Text style={[styles.note, { color: colors.faint }]}>
          Downloads are local. There is no account, no cloud and no telemetry. Resume, retries,
          segment planning and protocol handling all come from the same Rust crates the desktop
          app uses.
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
  brand: {
    gap: spacing.xs,
    paddingHorizontal: spacing.xs,
  },
  name: {
    ...typography.title,
  },
  tagline: {
    ...typography.body,
    lineHeight: 21,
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
