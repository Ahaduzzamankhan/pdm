import React, { useEffect, useState } from 'react';
import { ScrollView, StyleSheet, Switch, Text, TextInput, View } from 'react-native';
import { useNavigation } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { PressableScale } from '../../components/PressableScale';
import { Screen } from '../../components/Screen';
import { Section } from '../../components/Section';
import { SettingRow } from '../../components/SettingRow';
import type { RootStackParamList } from '../../navigation/types';
import { pdmEngine, settingsBridge } from '../../services/engine';
import { useSettings } from '../../store/settings';
import { useTheme } from '../../theme/ThemeProvider';
import { radius, spacing, typography } from '../../theme/tokens';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

export function NetworkSettingsScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const { colors } = useTheme();
  const { settings, update } = useSettings();
  const [limit, setLimit] = useState(String(settings.speedLimitKbps));

  useEffect(() => {
    setLimit(String(settings.speedLimitKbps));
  }, [settings.speedLimitKbps]);

  const applyLimit = () => {
    const value = Math.max(0, Number.parseInt(limit, 10) || 0);
    setLimit(String(value));
    update('speedLimitKbps', value);
    void pdmEngine.setSpeedLimit(value);
  };

  return (
    <Screen title="Network" onBack={() => navigation.goBack()}>
      <ScrollView contentContainerStyle={styles.content}>
        <Section title="Connection policy">
          <SettingRow
            title="Wi-Fi only"
            description="New transfers wait until the device is on Wi-Fi"
            right={
              <Switch
                value={settings.wifiOnly}
                onValueChange={value => {
                  update('wifiOnly', value);
                  settingsBridge.setWifiOnly(value);
                }}
                trackColor={{ false: colors.surfaceAlt, true: colors.primary }}
                thumbColor={colors.surface}
              />
            }
          />
          <SettingRow
            title="Plain HTTP"
            description="Allowed for servers without HTTPS"
            value="On"
          />
        </Section>

        <Section title="Speed">
          <SettingRow
            title="Global limit"
            description="KiB/s for all downloads; 0 means no limit"
            right={
              <TextInput
                value={limit}
                onChangeText={text => setLimit(text.replace(/[^0-9]/g, ''))}
                onEndEditing={applyLimit}
                keyboardType="number-pad"
                style={[
                  styles.input,
                  { color: colors.text, borderColor: colors.border, backgroundColor: colors.surfaceAlt },
                ]}
                accessibilityLabel="Global speed limit in KiB per second"
              />
            }
          />

        </Section>

        <PressableScale onPress={applyLimit} accessibilityLabel="Apply speed limit">
          <View style={[styles.button, { backgroundColor: colors.primary }]}>
            <Text style={[styles.buttonText, { color: colors.onPrimary }]}>Apply speed limit</Text>
          </View>
        </PressableScale>

        <Section title="Proxy">
          <SettingRow
            title="Proxy"
            description="The engine accepts http, https and socks5 URLs"
            value="Not configured"
          />
        </Section>

        <Text style={[styles.note, { color: colors.faint }]}>
          TLS certificates are always verified. A torrent or FTP transfer that loses the network
          reconnects on its own and continues from the bytes already on disk.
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
  input: {
    ...typography.metric,
    minWidth: 76,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.sm,
    paddingHorizontal: spacing.sm,
    paddingVertical: spacing.xs,
    textAlign: 'right',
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
