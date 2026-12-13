import React from 'react';
import { StyleSheet, View, type ViewStyle } from 'react-native';

export type IconName =
  | 'download'
  | 'pause'
  | 'play'
  | 'close'
  | 'search'
  | 'plus'
  | 'sliders'
  | 'folder'
  | 'bell'
  | 'signal'
  | 'info'
  | 'chevron'
  | 'grid'
  | 'trash'
  | 'check'
  | 'alert'
  | 'link'
  | 'clock'
  | 'sun'
  | 'moon';

interface IconProps {
  name: IconName;
  size?: number;
  color: string;
}

const STROKE = 1.8;

/**
 * One hand-drawn geometric icon set. Every icon shares the same stroke weight
 * and box, so the UI stays visually consistent without an icon dependency.
 */
export function Icon({ name, size = 20, color }: IconProps): React.JSX.Element {
  const bar = (width: number, height: number, style?: ViewStyle): React.JSX.Element => (
    <View
      style={[
        { width, height, borderRadius: height / 2, backgroundColor: color },
        style,
      ]}
    />
  );

  const ring = (diameter: number, thickness = STROKE): React.JSX.Element => (
    <View
      style={{
        width: diameter,
        height: diameter,
        borderRadius: diameter / 2,
        borderWidth: thickness,
        borderColor: color,
      }}
    />
  );

  let content: React.ReactNode;
  switch (name) {
    case 'download':
      content = (
        <>
          {bar(2, size * 0.46, { position: 'absolute', top: size * 0.1 })}
          {bar(2, size * 0.34, {
            position: 'absolute',
            top: size * 0.4,
            left: size * 0.22,
            transform: [{ rotate: '45deg' }],
          })}
          {bar(2, size * 0.34, {
            position: 'absolute',
            top: size * 0.4,
            right: size * 0.22,
            transform: [{ rotate: '-45deg' }],
          })}
          {bar(size * 0.66, 2, { position: 'absolute', bottom: size * 0.1 })}
        </>
      );
      break;
    case 'pause':
      content = (
        <View style={{ flexDirection: 'row', gap: size * 0.22 }}>
          {bar(size * 0.16, size * 0.62)}
          {bar(size * 0.16, size * 0.62)}
        </View>
      );
      break;
    case 'play':
      content = (
        <View
          style={{
            width: 0,
            height: 0,
            borderTopWidth: size * 0.3,
            borderBottomWidth: size * 0.3,
            borderLeftWidth: size * 0.48,
            borderTopColor: 'transparent',
            borderBottomColor: 'transparent',
            borderLeftColor: color,
            marginLeft: size * 0.1,
          }}
        />
      );
      break;
    case 'close':
      content = (
        <>
          {bar(2, size * 0.7, { position: 'absolute', transform: [{ rotate: '45deg' }] })}
          {bar(2, size * 0.7, { position: 'absolute', transform: [{ rotate: '-45deg' }] })}
        </>
      );
      break;
    case 'search':
      content = (
        <>
          <View
            style={{
              position: 'absolute',
              top: size * 0.1,
              left: size * 0.1,
              width: size * 0.56,
              height: size * 0.56,
              borderRadius: size * 0.28,
              borderWidth: STROKE,
              borderColor: color,
            }}
          />
          {bar(2, size * 0.3, {
            position: 'absolute',
            right: size * 0.1,
            bottom: size * 0.14,
            transform: [{ rotate: '-45deg' }],
          })}
        </>
      );
      break;
    case 'plus':
      content = (
        <>
          {bar(size * 0.62, 2, { position: 'absolute' })}
          {bar(2, size * 0.62, { position: 'absolute' })}
        </>
      );
      break;
    case 'sliders':
      content = (
        <>
          {bar(size * 0.7, 2, { position: 'absolute', top: size * 0.25 })}
          {bar(size * 0.7, 2, { position: 'absolute', top: size * 0.5 })}
          {bar(size * 0.7, 2, { position: 'absolute', top: size * 0.75 })}
          {ring(size * 0.2, 2)}
          <View
            style={{
              position: 'absolute',
              width: size * 0.2,
              height: size * 0.2,
              borderRadius: size * 0.1,
              borderWidth: 2,
              borderColor: color,
              left: size * 0.18,
            }}
          />
          <View
            style={{
              position: 'absolute',
              width: size * 0.2,
              height: size * 0.2,
              borderRadius: size * 0.1,
              borderWidth: 2,
              borderColor: color,
              right: size * 0.18,
            }}
          />
        </>
      );
      break;
    case 'folder':
      content = (
        <View
          style={{
            width: size * 0.76,
            height: size * 0.56,
            borderWidth: STROKE,
            borderColor: color,
            borderRadius: 3,
            marginTop: size * 0.12,
          }}
        >
          <View
            style={{
              position: 'absolute',
              top: -size * 0.14,
              left: -STROKE,
              width: size * 0.34,
              height: size * 0.14,
              borderTopLeftRadius: 3,
              borderTopRightRadius: 3,
              borderWidth: STROKE,
              borderBottomWidth: 0,
              borderColor: color,
            }}
          />
        </View>
      );
      break;
    case 'bell':
      content = (
        <>
          <View
            style={{
              width: size * 0.48,
              height: size * 0.44,
              borderWidth: STROKE,
              borderColor: color,
              borderTopLeftRadius: size * 0.24,
              borderTopRightRadius: size * 0.24,
              borderBottomWidth: 0,
              marginTop: size * 0.16,
            }}
          />
          {bar(size * 0.62, 2, { position: 'absolute', top: size * 0.6 })}
          {bar(size * 0.16, 2, { position: 'absolute', top: size * 0.7 })}
        </>
      );
      break;
    case 'signal':
      content = (
        <View style={{ flexDirection: 'row', alignItems: 'flex-end', gap: 3 }}>
          {bar(3, size * 0.3, { position: 'relative' })}
          {bar(3, size * 0.46, { position: 'relative' })}
          {bar(3, size * 0.62, { position: 'relative' })}
        </View>
      );
      break;
    case 'info':
      content = (
        <>
          {ring(size * 0.76)}
          {bar(2, size * 0.28, { position: 'absolute', top: size * 0.38 })}
          <View
            style={{
              position: 'absolute',
              top: size * 0.26,
              width: 2,
              height: 2,
              borderRadius: 1,
              backgroundColor: color,
            }}
          />
        </>
      );
      break;
    case 'chevron':
      content = (
        <View
          style={{
            width: size * 0.34,
            height: size * 0.34,
            borderRightWidth: STROKE,
            borderBottomWidth: STROKE,
            borderColor: color,
            transform: [{ rotate: '-45deg' }],
            marginLeft: -size * 0.08,
          }}
        />
      );
      break;
    case 'grid':
      content = (
        <View style={{ flexDirection: 'row', flexWrap: 'wrap', width: size * 0.66, gap: 3 }}>
          {[0, 1, 2, 3].map(index => (
            <View
              key={index}
              style={{
                width: size * 0.3,
                height: size * 0.3,
                borderRadius: 2,
                borderWidth: STROKE,
                borderColor: color,
              }}
            />
          ))}
        </View>
      );
      break;
    case 'trash':
      content = (
        <>
          {bar(size * 0.6, 2, { position: 'absolute', top: size * 0.2 })}
          {bar(size * 0.18, 2, { position: 'absolute', top: size * 0.12 })}
          <View
            style={{
              width: size * 0.44,
              height: size * 0.5,
              borderWidth: STROKE,
              borderTopWidth: 0,
              borderColor: color,
              borderBottomLeftRadius: 3,
              borderBottomRightRadius: 3,
              marginTop: size * 0.1,
            }}
          />
        </>
      );
      break;
    case 'check':
      content = (
        <>
          {bar(2, size * 0.26, {
            position: 'absolute',
            left: size * 0.22,
            top: size * 0.4,
            transform: [{ rotate: '-45deg' }],
          })}
          {bar(2, size * 0.44, {
            position: 'absolute',
            left: size * 0.42,
            top: size * 0.34,
            transform: [{ rotate: '45deg' }],
          })}
        </>
      );
      break;
    case 'alert':
      content = (
        <>
          <View
            style={{
              width: 0,
              height: 0,
              borderLeftWidth: size * 0.4,
              borderRightWidth: size * 0.4,
              borderBottomWidth: size * 0.66,
              borderLeftColor: 'transparent',
              borderRightColor: 'transparent',
              borderBottomColor: color,
            }}
          />
          {bar(2, size * 0.24, { position: 'absolute', top: size * 0.42 })}
        </>
      );
      break;
    case 'link':
      content = (
        <>
          <View
            style={{
              width: size * 0.38,
              height: size * 0.2,
              borderRadius: size * 0.1,
              borderWidth: STROKE,
              borderColor: color,
              transform: [{ rotate: '-30deg' }],
              marginLeft: -size * 0.14,
            }}
          />
          <View
            style={{
              width: size * 0.38,
              height: size * 0.2,
              borderRadius: size * 0.1,
              borderWidth: STROKE,
              borderColor: color,
              transform: [{ rotate: '-30deg' }],
              marginLeft: size * 0.1,
            }}
          />
        </>
      );
      break;
    case 'clock':
      content = (
        <>
          {ring(size * 0.74)}
          {bar(2, size * 0.22, { position: 'absolute', top: size * 0.3 })}
          {bar(2, size * 0.18, {
            position: 'absolute',
            top: size * 0.5,
            transform: [{ rotate: '-70deg' }],
          })}
        </>
      );
      break;
    case 'sun':
      content = (
        <>
          {ring(size * 0.44, 2)}
          {bar(2, size * 0.14, { position: 'absolute', top: size * 0.02 })}
          {bar(2, size * 0.14, { position: 'absolute', bottom: size * 0.02 })}
          {bar(size * 0.14, 2, { position: 'absolute', left: size * 0.02 })}
          {bar(size * 0.14, 2, { position: 'absolute', right: size * 0.02 })}
        </>
      );
      break;
    case 'moon':
      content = (
        <View
          style={{
            width: size * 0.62,
            height: size * 0.62,
            borderRadius: size * 0.31,
            borderWidth: 2,
            borderColor: color,
            borderTopColor: 'transparent',
            transform: [{ rotate: '-35deg' }],
          }}
        />
      );
      break;
    default:
      content = ring(size * 0.4, 2);
  }

  return (
    <View style={[styles.box, { width: size, height: size }]} accessibilityElementsHidden>
      {content}
    </View>
  );
}

const styles = StyleSheet.create({
  box: {
    alignItems: 'center',
    justifyContent: 'center',
  },
});
