import type { NavigatorScreenParams } from '@react-navigation/native';

import type { CategoryKey } from '../utils/format';

export type TabsParamList = {
  Downloads: { category?: CategoryKey } | undefined;
  Categories: undefined;
  Settings: undefined;
};

export type RootStackParamList = {
  Tabs: NavigatorScreenParams<TabsParamList> | undefined;
  Add: { prefill?: string } | undefined;
  Details: { id: string };
  SettingsGeneral: undefined;
  SettingsDownloads: undefined;
  SettingsNetwork: undefined;
  SettingsConnections: undefined;
  SettingsStorage: undefined;
  SettingsNotifications: undefined;
  SettingsAppearance: undefined;
  SettingsAbout: undefined;
};
