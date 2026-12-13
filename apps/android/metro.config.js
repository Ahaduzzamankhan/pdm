const { getDefaultConfig, mergeConfig } = require('@react-native/metro-config');

/**
 * Default Metro config. Kept explicit so a future resolver change has one
 * place to live.
 */
const config = {};

module.exports = mergeConfig(getDefaultConfig(__dirname), config);
