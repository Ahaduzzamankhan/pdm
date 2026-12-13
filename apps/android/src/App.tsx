import React from 'react';
import { StatusBar, StyleSheet } from 'react-native';
import {
  DarkTheme,
  DefaultTheme,
  NavigationContainer,
  type Theme,
} from '@react-navigation/native';
import { createNativeStackNavigator } from '@react-navigation/native-stack';
import { GestureHandlerRootView } from 'react-native-gesture-handler';
import { SafeAreaProvider } from 'react-native-safe-area-context';

import { MainTabs } from './navigation/MainTabs';
import type { RootStackParamList } from './navigation/types';
import { AddDownloadScreen } from './screens/AddDownloadScreen';
import { DownloadDetailsScreen } from './screens/DownloadDetailsScreen';
import { AboutSettingsScreen } from './screens/settings/AboutSettingsScreen';
import { AppearanceSettingsScreen } from './screens/settings/AppearanceSettingsScreen';
import { ConnectionsSettingsScreen } from './screens/settings/ConnectionsSettingsScreen';
import { DownloadsSettingsScreen } from './screens/settings/DownloadsSettingsScreen';
import { GeneralSettingsScreen } from './screens/settings/GeneralSettingsScreen';
import { NetworkSettingsScreen } from './screens/settings/NetworkSettingsScreen';
import { NotificationsSettingsScreen } from './screens/settings/NotificationsSettingsScreen';
import { StorageSettingsScreen } from './screens/settings/StorageSettingsScreen';
import { DownloadsProvider } from './store/downloads';
import { SettingsProvider } from './store/settings';
import { ThemeProvider, useTheme } from './theme/ThemeProvider';

const Stack = createNativeStackNavigator<RootStackParamList>();

function RootNavigator(): React.JSX.Element {
  const { colors, dark } = useTheme();
  const base = dark ? DarkTheme : DefaultTheme;
  const theme: Theme = {
    ...base,
    colors: {
      ...base.colors,
      background: colors.bg,
      card: colors.surface,
      text: colors.text,
      border: colors.border,
      primary: colors.primary,
      notification: colors.danger,
    },
  };

  return (
    <NavigationContainer theme={theme}>
      <StatusBar
        barStyle={dark ? 'light-content' : 'dark-content'}
        backgroundColor={colors.bg}
      />
      <Stack.Navigator
        initialRouteName="Tabs"
        screenOptions={{
          headerShown: false,
          animation: 'slide_from_right',
          contentStyle: { backgroundColor: colors.bg },
        }}
      >
        <Stack.Screen name="Tabs" component={MainTabs} />
        <Stack.Screen
          name="Add"
          component={AddDownloadScreen}
          options={{ presentation: 'modal', animation: 'slide_from_bottom' }}
        />
        <Stack.Screen name="Details" component={DownloadDetailsScreen} />
        <Stack.Screen name="SettingsGeneral" component={GeneralSettingsScreen} />
        <Stack.Screen name="SettingsDownloads" component={DownloadsSettingsScreen} />
        <Stack.Screen name="SettingsNetwork" component={NetworkSettingsScreen} />
        <Stack.Screen name="SettingsConnections" component={ConnectionsSettingsScreen} />
        <Stack.Screen name="SettingsStorage" component={StorageSettingsScreen} />
        <Stack.Screen name="SettingsNotifications" component={NotificationsSettingsScreen} />
        <Stack.Screen name="SettingsAppearance" component={AppearanceSettingsScreen} />
        <Stack.Screen name="SettingsAbout" component={AboutSettingsScreen} />
      </Stack.Navigator>
    </NavigationContainer>
  );
}

export default function App(): React.JSX.Element {
  return (
    <GestureHandlerRootView style={styles.root}>
      <SafeAreaProvider>
        <ThemeProvider>
          <SettingsProvider>
            <DownloadsProvider>
              <RootNavigator />
            </DownloadsProvider>
          </SettingsProvider>
        </ThemeProvider>
      </SafeAreaProvider>
    </GestureHandlerRootView>
  );
}

const styles = StyleSheet.create({
  root: {
    flex: 1,
  },
});
