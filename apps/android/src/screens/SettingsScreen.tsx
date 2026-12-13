import React from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useNavigation } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { Screen } from '../components/Screen';
import { Section } from '../components/Section';
import { SettingRow } from '../components/SettingRow';
import type { RootStackParamList } from '../navigation/types';
import { useDownloads } from '../store/downloads';
import { useTheme } from '../theme/ThemeProvider';
import { spacing, typography } from '../theme/tokens';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

export function SettingsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors } = useTheme();
  const { info } = useDownloads();

  return (
    <Screen title="Settings" subtitle={info ? `Engine ${info.version}` : 'Shared Rust engine'}>
      <ScrollView contentContainerStyle={styles.content}>
        <Section title="Application">
          <SettingRow
            title="General"
            icon="sliders"
            description="Startup, clipboard, finished tasks"
            onPress={() => navigation.navigate('SettingsGeneral')}
          />
          <SettingRow
            title="Downloads"
            icon="download"
            description="Defaults for every new download"
            onPress={() => navigation.navigate('SettingsDownloads')}
          />
          <SettingRow
            title="Appearance"
            icon="sun"
            description="Theme, light and dark"
            onPress={() => navigation.navigate('SettingsAppearance')}
          />
          <SettingRow
            title="Notifications"
            icon="bell"
            description="Progress and completion alerts"
            onPress={() => navigation.navigate('SettingsNotifications')}
          />
        </Section>

        <Section title="Engine">
          <SettingRow
            title="Network"
            icon="signal"
            description="Wi-Fi only, speed limit, proxy"
            onPress={() => navigation.navigate('SettingsNetwork')}
          />
          <SettingRow
            title="Connections"
            icon="link"
            description="Parallel streams and concurrency"
            onPress={() => navigation.navigate('SettingsConnections')}
          />
          <SettingRow
            title="Storage"
            icon="folder"
            description="Destination folder and cleanup"
            onPress={() => navigation.navigate('SettingsStorage')}
          />
        </Section>

        <Section title="Information">
          <SettingRow
            title="About PDM"
            icon="info"
            description="Version and protocol support"
            onPress={() => navigation.navigate('SettingsAbout')}
          />
        </Section>

        <View style={styles.footer}>
          <Text style={[styles.footerText, { color: colors.faint }]}>
            One shared Rust engine. Android only supplies storage, notifications and lifecycle.
          </Text>
        </View>
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  content: {
    padding: spacing.lg,
    gap: spacing.xl,
    paddingBottom: spacing.xxl * 2,
  },
  footer: {
    paddingHorizontal: spacing.xs,
  },
  footerText: {
    ...typography.caption,
    lineHeight: 17,
  },
});
