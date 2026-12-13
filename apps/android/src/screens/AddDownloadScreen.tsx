import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Clipboard,
  KeyboardAvoidingView,
  Platform,
  ScrollView,
  StyleSheet,
  Switch,
  Text,
  TextInput,
  View,
} from 'react-native';
import { useNavigation, useRoute, type RouteProp } from '@react-navigation/native';
import type { NativeStackNavigationProp } from '@react-navigation/native-stack';

import { Icon } from '../components/Icon';
import { PressableScale } from '../components/PressableScale';
import { Screen } from '../components/Screen';
import { Section } from '../components/Section';
import { SettingRow } from '../components/SettingRow';
import { Stepper } from '../components/Stepper';
import type { RootStackParamList } from '../navigation/types';
import { pdmEngine } from '../services/engine';
import { useDownloads } from '../store/downloads';
import { useSettings } from '../store/settings';
import { useTheme } from '../theme/ThemeProvider';
import { radius, spacing, typography } from '../theme/tokens';
import type { ProbeResult } from '../types/engine';
import { formatBytes, truncateMiddle } from '../utils/format';

type Navigation = NativeStackNavigationProp<RootStackParamList>;

const LINK_PATTERN = /^(https?|ftp|ftps|sftp|magnet|torrent):/i;

export function AddDownloadScreen(): React.JSX.Element {
  const navigation = useNavigation<Navigation>();
  const route = useRoute<RouteProp<RootStackParamList, 'Add'>>();
  const { colors } = useTheme();
  const { add } = useDownloads();
  const { settings, defaultDirectory } = useSettings();

  const [url, setUrl] = useState(route.params?.prefill ?? '');
  const [fileName, setFileName] = useState('');
  const [connections, setConnections] = useState(settings.connectionsPerDownload);
  const [speedLimit, setSpeedLimit] = useState(String(settings.speedLimitKbps));
  const [startNow, setStartNow] = useState(settings.autoStart);
  const [probe, setProbe] = useState<ProbeResult | null>(null);
  const [checking, setChecking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [clipboardLink, setClipboardLink] = useState<string | null>(null);

  useEffect(() => {
    if (!settings.clipboardDetection) {
      return;
    }
    let active = true;
    Clipboard.getString()
      .then(text => {
        const trimmed = (text ?? '').trim();
        if (active && LINK_PATTERN.test(trimmed) && trimmed !== url) {
          setClipboardLink(trimmed);
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
    // Read the clipboard once for the screen; never on every keystroke.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings.clipboardDetection]);

  const check = useCallback(async () => {
    const trimmed = url.trim();
    if (!trimmed) {
      setMessage('Paste a link first.');
      return;
    }
    setChecking(true);
    setMessage(null);
    try {
      const result = await pdmEngine.probe(trimmed);
      setProbe(result);
      if (!fileName.trim() && result.fileName) {
        setFileName(result.fileName);
      }
    } catch (cause) {
      setProbe(null);
      setMessage(cause instanceof Error ? cause.message : 'The link could not be checked.');
    } finally {
      setChecking(false);
    }
  }, [url, fileName]);

  const submit = useCallback(async () => {
    const trimmed = url.trim();
    if (!trimmed) {
      setMessage('Paste a link first.');
      return;
    }
    setBusy(true);
    setMessage(null);
    try {
      await add({
        url: trimmed,
        fileName: fileName.trim() || undefined,
        connections,
        speedLimitKbps: Number.parseInt(speedLimit, 10) || 0,
        startNow,
      });
      navigation.goBack();
    } catch (cause) {
      setMessage(cause instanceof Error ? cause.message : 'The download was not added.');
    } finally {
      setBusy(false);
    }
  }, [add, connections, fileName, navigation, speedLimit, startNow, url]);

  const location = useMemo(
    () => truncateMiddle(defaultDirectory || settings.defaultDirectory || 'App storage', 38),
    [defaultDirectory, settings.defaultDirectory],
  );

  return (
    <Screen title="Add download" subtitle="One link, any protocol" onBack={() => navigation.goBack()}>
      <KeyboardAvoidingView
        style={styles.flex}
        behavior={Platform.OS === 'ios' ? 'padding' : undefined}
      >
        <ScrollView contentContainerStyle={styles.content} keyboardShouldPersistTaps="handled">
          <View style={styles.block}>
            <Text style={[styles.label, { color: colors.muted }]}>LINK</Text>
            <TextInput
              value={url}
              onChangeText={text => {
                setUrl(text);
                setProbe(null);
                setMessage(null);
              }}
              placeholder="https://, ftp://, sftp://, magnet:"
              placeholderTextColor={colors.faint}
              autoCapitalize="none"
              autoCorrect={false}
              multiline
              style={[
                styles.input,
                styles.multiline,
                { backgroundColor: colors.surface, borderColor: colors.border, color: colors.text },
              ]}
              accessibilityLabel="Download link"
            />
            {clipboardLink && clipboardLink !== url ? (
              <PressableScale
                onPress={() => {
                  setUrl(clipboardLink);
                  setClipboardLink(null);
                }}
                accessibilityLabel="Use the link from the clipboard"
              >
                <View style={[styles.clipboard, { borderColor: colors.border }]}>
                  <Icon name="link" size={16} color={colors.primary} />
                  <Text style={[styles.clipboardText, { color: colors.muted }]} numberOfLines={1}>
                    From clipboard: {truncateMiddle(clipboardLink, 34)}
                  </Text>
                  <Text style={[styles.use, { color: colors.primary }]}>Use</Text>
                </View>
              </PressableScale>
            ) : null}
            <Text style={[styles.hint, { color: colors.faint }]}>
              HTTP, HTTPS, FTP, FTPS, SFTP, magnet links and torrent URLs are accepted.
            </Text>
          </View>

          <View style={styles.actions}>
            <PressableScale onPress={() => void check()} disabled={checking} style={styles.flex}>
              <View style={[styles.secondaryButton, { borderColor: colors.border }]}>
                <Text style={[styles.secondaryText, { color: colors.text }]}>
                  {checking ? 'Checking…' : 'Check link'}
                </Text>
              </View>
            </PressableScale>
            <PressableScale onPress={() => void submit()} disabled={busy} style={styles.flex}>
              <View style={[styles.primaryButton, { backgroundColor: colors.primary }]}>
                <Text style={[styles.primaryText, { color: colors.onPrimary }]}>
                  {busy ? 'Adding…' : 'Add download'}
                </Text>
              </View>
            </PressableScale>
          </View>

          {message ? (
            <Text style={[styles.message, { color: colors.danger }]}>{message}</Text>
          ) : null}

          {probe ? (
            <View
              style={[styles.infoCard, { backgroundColor: colors.surface, borderColor: colors.border }]}
            >
              <Text style={[styles.infoName, { color: colors.text }]} numberOfLines={2}>
                {probe.fileName}
              </Text>
              <View style={styles.infoGrid}>
                <Info label="Size" value={probe.totalBytes > 0 ? formatBytes(probe.totalBytes) : 'Unknown'} />
                <Info label="Ranges" value={probe.supportsRanges ? 'Yes' : 'No'} />
                <Info label="Type" value={probe.contentType ?? 'Unknown'} />
              </View>
            </View>
          ) : null}

          <View style={styles.block}>
            <Text style={[styles.label, { color: colors.muted }]}>FILE NAME</Text>
            <TextInput
              value={fileName}
              onChangeText={setFileName}
              placeholder="Taken from the link"
              placeholderTextColor={colors.faint}
              autoCapitalize="none"
              autoCorrect={false}
              style={[
                styles.input,
                { backgroundColor: colors.surface, borderColor: colors.border, color: colors.text },
              ]}
              accessibilityLabel="File name"
            />
          </View>

          <Section title="Configuration" footnote="The Rust engine applies these values to the real transfer.">
            <SettingRow
              title="Connections"
              description="Parallel streams for this file"
              right={<Stepper value={connections} min={1} max={32} onChange={setConnections} />}
            />
            <SettingRow
              title="Speed limit"
              description="KiB/s; 0 means no limit"
              right={
                <TextInput
                  value={speedLimit}
                  onChangeText={text => setSpeedLimit(text.replace(/[^0-9]/g, ''))}
                  keyboardType="number-pad"
                  style={[styles.smallInput, { color: colors.text, borderColor: colors.border }]}
                  accessibilityLabel="Speed limit"
                />
              }
            />
            <SettingRow
              title="Start now"
              description="Otherwise the task waits in the queue"
              right={
                <Switch
                  value={startNow}
                  onValueChange={setStartNow}
                  trackColor={{ false: colors.surfaceAlt, true: colors.primary }}
                  thumbColor={colors.surface}
                />
              }
            />
            <SettingRow title="Location" value={location} icon="folder" />
          </Section>
        </ScrollView>
      </KeyboardAvoidingView>
    </Screen>
  );
}

function Info({ label, value }: { label: string; value: string }): React.JSX.Element {
  const { colors } = useTheme();
  return (
    <View style={styles.infoCell}>
      <Text style={[styles.infoLabel, { color: colors.faint }]}>{label}</Text>
      <Text style={[styles.infoValue, { color: colors.text }]} numberOfLines={1}>
        {value}
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  flex: {
    flex: 1,
  },
  content: {
    padding: spacing.lg,
    gap: spacing.xl,
    paddingBottom: spacing.xxl * 2,
  },
  block: {
    gap: spacing.sm,
  },
  label: {
    ...typography.caption,
    letterSpacing: 0.8,
    fontWeight: '600',
  },
  input: {
    ...typography.body,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.md,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.md,
    minHeight: 48,
  },
  multiline: {
    minHeight: 80,
    textAlignVertical: 'top',
  },
  smallInput: {
    ...typography.metric,
    minWidth: 64,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.sm,
    paddingHorizontal: spacing.sm,
    paddingVertical: spacing.xs,
    textAlign: 'right',
  },
  hint: {
    ...typography.caption,
    lineHeight: 17,
  },
  clipboard: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.sm,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
  },
  clipboardText: {
    ...typography.caption,
    flex: 1,
  },
  use: {
    ...typography.label,
  },
  actions: {
    flexDirection: 'row',
    gap: spacing.sm,
  },
  secondaryButton: {
    height: 48,
    borderRadius: radius.md,
    borderWidth: StyleSheet.hairlineWidth,
    alignItems: 'center',
    justifyContent: 'center',
  },
  secondaryText: {
    ...typography.body,
    fontWeight: '500',
  },
  primaryButton: {
    height: 48,
    borderRadius: radius.md,
    alignItems: 'center',
    justifyContent: 'center',
  },
  primaryText: {
    ...typography.body,
    fontWeight: '600',
  },
  message: {
    ...typography.body,
  },
  infoCard: {
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: radius.md,
    padding: spacing.md,
    gap: spacing.md,
  },
  infoName: {
    ...typography.heading,
  },
  infoGrid: {
    flexDirection: 'row',
    gap: spacing.md,
  },
  infoCell: {
    flex: 1,
    gap: 2,
  },
  infoLabel: {
    ...typography.caption,
  },
  infoValue: {
    ...typography.caption,
    fontWeight: '500',
  },
});
