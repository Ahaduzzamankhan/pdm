import React, { useEffect, useState } from 'react';
import { ScrollView, StyleSheet, Switch, Text, View } from 'react-native';
import { useNavigation } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { PressableScale } from '../../components/PressableScale';
import { Screen } from '../../components/Screen';
import { Section } from '../../components/Section';
import { SettingRow } from '../../components/SettingRow';
import type { RootStackParamList } from '../../navigation/types';
import { settingsBridge } from '../../services/engine';
import { useSettings } from '../../store/settings';
import { useTheme } from '../../theme/ThemeProvider';
import { radius, spacing, typography } from '../../theme/tokens';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

export function NotificationsSettingsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors } = useTheme();
  const { settings, update } = useSettings();
  const [allowed, setAllowed] = useState(false);

  useEffect(() => {
    let active = true;
    settingsBridge
      .notificationsAllowed()
      .then(value => {
        if (active) {
          setAllowed(value);
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, []);

  return (
    <Screen title="Notifications" onBack={() => navigation.goBack()}>
      <ScrollView contentContainerStyle={styles.content}>
        <Section title="Download alerts">
          <SettingRow
            title="Progress notification"
            description="One persistent notification while transfers run"
            right={
              <Switch
                value={settings.notifications}
                onValueChange={value => update('notifications', value)}
                trackColor={{ false: colors.surfaceAlt, true: colors.primary }}
                thumbColor={colors.surface}
              />
            }
          />
          <SettingRow
            title="Completion alerts"
            description="A short alert when a task finishes"
            right={
              <Switch
                value={settings.completionNotifications}
                onValueChange={value => update('completionNotifications', value)}
                trackColor={{ false: colors.surfaceAlt, true: colors.primary }}
                thumbColor={colors.surface}
              />
            }
          />
        </Section>

        <Section title="Android permission">
          <SettingRow
            title="Notification permission"
            description="Android 13 and later ask the user"
            value={allowed ? 'Allowed' : 'Not allowed'}
          />
        </Section>

        {!allowed ? (
          <PressableScale
            onPress={() => settingsBridge.requestNotifications()}
            accessibilityLabel="Request notification permission"
          >
            <View style={[styles.button, { backgroundColor: colors.primary }]}>
              <Text style={[styles.buttonText, { color: colors.onPrimary }]}>
                Allow notifications
              </Text>
            </View>
          </PressableScale>
        ) : null}

        <Text style={[styles.note, { color: colors.faint }]}>
          The download service keeps running while the screen is off. Android may still stop it
          when the battery is very low or the app is force-stopped.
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
  button: {
    height: 46,
    borderRadius: radius.md,
    alignItems: 'center',
    justifyContent: 'center',
  },
  buttonText: {
    ...typography.body,
    fontWeight: '600',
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
